//! The player sends MIDI attacks once. Preview and export sample the same immutable performance.
mod anatomy;
mod camera;
mod fingering;
mod point;
mod pose;
mod skin;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Note {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub velocity: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Event {
    pub start: f64,
    pub end: f64,
    pub center: f64,
    pub keys: [Option<Note>; 5],
    // Distance back to the strike that still occupies each finger.
    pub held: [u32; 5],
    pub position: [u8; 5],
    pub touch: pose::Touch,
}

// Pitch in white-key widths, with A0 at 0.5 and C8 at 51.5.
fn key(pitch: u8) -> f64 {
    const OCTAVE: [f64; 12] = [0.5, 1., 1.5, 2., 2.5, 3.5, 4., 4.5, 5., 5.5, 6., 6.5];
    (pitch / 12) as f64 * 7.0 + OCTAVE[usize::from(pitch % 12)] - 12.0
}

// Each iframe has a private WebAssembly instance. No pointers into JavaScript
// memory survive a call, and the hot frame path needs no allocation or IPC.
const HAND_SIZE: usize = anatomy::HEADER + 5 * anatomy::STRIDE;
const HEADER: usize = 7;
const ELBOW_DEPTH: f64 = 11.1;
// Leave room for one visible attack at the lowest export rate.
const FRAME: f64 = 1. / 24.;
struct Performance {
    input: Vec<[f64; 6]>,
    events: [Vec<Event>; 2],
    camera: camera::Path,
    crossings: Vec<f64>,
    frame: [f64; HEADER + 2 * HAND_SIZE],
}

thread_local! {
    static SONG: std::cell::RefCell<Performance> = std::cell::RefCell::new(Performance {
        input: Vec::new(), events: Default::default(), camera: Default::default(), crossings: Vec::new(),
        frame: [0.0; HEADER + 2 * HAND_SIZE],
    });
}

#[no_mangle]
pub extern "C" fn input(count: usize) -> *mut [f64; 6] {
    SONG.with_borrow_mut(|song| {
        song.input.resize(count, [0.0; 6]);
        song.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn plan() {
    SONG.with_borrow_mut(|song| {
        song.input.retain(|&[start, end, pitch, velocity, ..]| {
            start >= 0.
                && end >= start
                && end.is_finite()
                && (21.0..=108.0).contains(&pitch)
                && velocity > 0.
        });
        // Frame the original performance, even when some parts could not be matched.
        song.camera = camera::Path::new(song.input.iter().map(
            |&[start, end, pitch, velocity, ..]| Note {
                start,
                end,
                pitch: pitch as u8,
                velocity: velocity.min(1.),
            },
        ));
        // A unison is one physical attack. Use the part that sustains it,
        // keeping the first written hand on ties and the strongest accent.
        song.input.retain(|n| n[4] == -1. || n[4] == 1.);
        for onset in song.input.chunk_by_mut(|a, b| a[0] == b[0]) {
            onset.sort_by_key(|n| n[2] as u8);
        }
        song.input.dedup_by(|copy, strike| {
            if copy[0] != strike[0] || copy[2] != strike[2] {
                return false;
            }
            if copy[1] > strike[1] {
                strike[1] = copy[1];
                strike[4] = copy[4];
            }
            strike[5] = strike[5].max(copy[5]);
            true
        });
        // Release the previous performance before allocating the next pair of hands.
        song.events = Default::default();
        let mut tracks = [Vec::new(), Vec::new()];
        for [start, end, pitch, velocity, side, intensity] in song.input.drain(..) {
            tracks[usize::from(side > 0.)].push(Note {
                start,
                end,
                pitch: pitch as u8,
                velocity: if intensity.is_finite() {
                    intensity.clamp(0., 1.)
                } else {
                    velocity.min(1.)
                },
            });
        }
        for (notes, side) in tracks.iter_mut().zip([-1., 1.]) {
            fingering::roll(notes, side);
        }
        song.events = [
            fingering::plan(&tracks[0], -1., &tracks[1]),
            fingering::plan(&tracks[1], 1., &tracks[0]),
        ];
        let [left, right] = &mut song.events;
        pose::handoffs(left, right);
        pose::handoffs(right, left);
        song.crossings = pose::crossings(&song.events);
    })
}

// At low frame rates preserve short attacks without changing the score.
fn contact_time(events: &[Event], t: f64, frame: f64) -> f64 {
    if !frame.is_finite() || frame <= 1. / 60. {
        return t;
    }
    let frame = frame.min(0.05);
    let i = events.partition_point(|e| e.start <= t);
    if let Some(e) = events[..i].last() {
        if t - e.start < frame {
            // A staggered chord can still hold earlier strikes from this frame.
            return fingering::contacts(events, i - 1)
                .filter(|n| t - n.start < frame && n.end >= e.start)
                .map(|n| n.end)
                .fold(t, f64::min);
        }
        if e.keys.iter().flatten().all(|n| n.end >= t) {
            return t;
        }
    }
    // Two incompatible attacks can fall between frames. Use the closer
    // free frame for the first, leaving the next frame for the second.
    if let [first, next, ..] = &events[i..] {
        if first.start - t < 0.5 * frame
            && next.start <= t + frame
            && first.keys.iter().flatten().any(|n| n.end < next.start)
        {
            return first.start;
        }
    }
    t
}

// Round a hard limit over a narrow band without overshooting it.
fn ease_limit(value: f64, limit: f64, band: f64) -> f64 {
    let blend = (band - (value - limit).abs()).max(0.);
    value.min(limit) - blend * blend / (4. * band)
}

#[no_mangle]
pub extern "C" fn sample(
    time: f64,
    aspect: f64,
    camera_on: bool,
    hands_on: bool,
    stopped: bool,
    frame_seconds: f64,
) -> *const f64 {
    SONG.with_borrow_mut(|song| {
        let (focus, span) = if camera_on {
            song.camera.at(time, aspect)
        } else {
            (26., 52.)
        };
        let screen = span / aspect;
        let height = ease_limit(0.28 * screen, 5.12, 0.6);
        let edge = (2. * focus.min(52. - focus) / span - 1.).max(0.);
        let tilt = 0.48 * height * aspect / span;
        let slope = tilt * edge / tilt.hypot(edge);
        let size = pose::size(slope);
        // Frame the cuff and button, keeping the rest of the forearm below the stage.
        let below_keys = ease_limit(0.34 * screen, 4. * size, 0.45 * size);
        let left_over = song.crossings.partition_point(|&start| start <= time) % 2 == 1;
        song.frame[..HEADER].copy_from_slice(&[
            focus,
            span,
            height,
            slope,
            size,
            below_keys,
            f64::from(left_over),
        ]);
        let elbows = if hands_on {
            pose::elbows(&song.events, time)
        } else {
            [0.; 2]
        };
        let (hands, _) = song.frame[HEADER..].as_chunks_mut::<HAND_SIZE>();
        for (i, out) in hands.iter_mut().enumerate() {
            let events = &song.events[i];
            if !hands_on || events.is_empty() {
                out[0] = 0.;
                continue;
            }
            let side = if i == 0 { -1. } else { 1. };
            let mut hand = pose::sample(
                events,
                &song.events[1 - i],
                side,
                if stopped {
                    0.
                } else {
                    contact_time(events, time, frame_seconds)
                },
                (height, focus, slope),
                (i == 0) == left_over,
            );
            if stopped {
                // Keep the opening fingering but unload the pads until Play.
                for tip in &mut hand.tips {
                    tip.hover += 0.18 * tip.weight;
                    tip.weight = 0.;
                }
            }
            let x = elbows[i] + (elbows[i] - focus) * slope;
            let elbow = (
                (x - hand.x) * side / size,
                ELBOW_DEPTH + (height - hand.y) / size,
            );
            anatomy::write(&hand, side, elbow, out);
        }
        song.frame.as_ptr()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anatomy::STRIDE;

    fn frame(t: f64, stopped: bool, fps: f64) -> [f64; HEADER + 2 * HAND_SIZE] {
        sample(t, 16. / 9., true, true, stopped, 1. / fps);
        SONG.with_borrow(|song| song.frame)
    }

    #[test]
    fn the_opening_chord_hovers_before_play_and_lands_on_frame_zero() {
        SONG.with_borrow_mut(|song| {
            song.input = [48., 52., 55., 61., 65., 68.]
                .map(|pitch| {
                    [
                        0.,
                        0.3,
                        pitch,
                        0.72,
                        if pitch < 60. { -1. } else { 1. },
                        0.72,
                    ]
                })
                .to_vec();
        });
        plan();
        let ready = frame(0., true, 60.);
        let playing = frame(0., false, 60.);
        for hand in [HEADER, HEADER + HAND_SIZE] {
            let fingers = hand + anatomy::HEADER..hand + HAND_SIZE;
            let idle = ready[fingers.clone()].as_chunks::<STRIDE>().0;
            let down = playing[fingers].as_chunks::<STRIDE>().0;
            assert_eq!(down.iter().filter(|f| f[0] == 1.).count(), 3);
            for (a, b) in idle.iter().zip(down) {
                assert_eq!(a[0], 0.);
                if b[0] == 1. {
                    assert!(a[13] > b[13] + 0.10);
                    assert!((a[11] - b[11]).hypot(a[12] - b[12]) < 0.15);
                }
            }
        }
        assert_eq!(ready, frame(0., true, 24.));
    }

    #[test]
    fn both_parts_in_unison_share_one_key_until_the_longer_release() {
        SONG.with_borrow_mut(|song| {
            song.input = vec![
                [0., 0.55, 48., 0.6, -1., 0.6],
                [0., 0.20, 60., 0.9, -1., 0.9],
                [0., 0.50, 67., 0.7, 1., 0.7],
                [0., 0.50, 60., 0.4, 1., 0.4],
                [0., 1.00, 60., 0.8, 0., 0.8],
            ];
        });
        plan();
        for t in [0., 0.32] {
            let pose = frame(t, false, 60.);
            let mut contacts = Vec::new();
            for hand in pose[HEADER..].as_chunks::<HAND_SIZE>().0 {
                for tip in hand[anatomy::HEADER..].as_chunks::<STRIDE>().0 {
                    if tip[0] == 1. {
                        contacts.push((tip[1] as u8, hand[0] as i8));
                    }
                }
            }
            contacts.sort_unstable();
            assert_eq!(contacts, [(48, -1), (60, 1), (67, 1)]);
        }
    }

    fn right_strikes(t: f64, fps: f64) -> Vec<u8> {
        frame(t, false, fps)[HEADER + HAND_SIZE + anatomy::HEADER..]
            .as_chunks::<STRIDE>()
            .0
            .iter()
            .filter(|tip| tip[0] == 1.)
            .map(|tip| tip[1] as u8)
            .collect()
    }

    #[test]
    fn a_short_chord_tone_shares_the_first_export_frame_with_a_long_one() {
        SONG.with_borrow_mut(|song| {
            song.input = vec![
                [0.002, 0.009, 60., 0.7, 1., 0.7],
                [0.002, 1., 64., 0.7, 1., 0.7],
            ]
        });
        plan();
        for fps in [24., 30., 60., 120.] {
            assert_eq!(right_strikes(1. / fps, fps), [60, 64]);
            assert_eq!(right_strikes(0.1, fps), [64]);
        }
    }

    #[test]
    fn a_staggered_octave_shares_one_frame_before_the_next_note() {
        SONG.with_borrow_mut(|song| {
            song.input = vec![
                [0.002, 0.125, 83., 0.7, 1., 0.7],
                [0.0025, 0.103, 71., 0.7, 1., 0.7],
                [0.109, 0.18, 82., 0.7, 1., 0.7],
            ]
        });
        plan();
        for fps in [24., 30., 60., 120.] {
            assert!(right_strikes(0., fps).is_empty());
            assert_eq!(right_strikes(1. / fps, fps), [71, 83]);
            assert_eq!(right_strikes(0.109, fps), [82]);
        }
    }

    #[test]
    fn visual_dynamics_and_unassigned_notes_preserve_camera_and_playable_strikes() {
        let play = |side, intensity| {
            SONG.with_borrow_mut(|song| song.input = vec![[0., 1., 84., 0.8, side, intensity]]);
            plan();
            frame(0., false, 60.)
        };
        let quiet = play(1., 0.);
        let loud = play(1., 1.);
        let unassigned = play(0., 0.8);
        assert_eq!(&quiet[..HEADER], &loud[..HEADER]);
        assert_eq!(&quiet[..HEADER], &unassigned[..HEADER]);
        assert_ne!(quiet[0], 26.);
        assert_eq!(unassigned[HEADER], 0.);
        assert_eq!(unassigned[HEADER + HAND_SIZE], 0.);
        let right = HEADER + HAND_SIZE;
        assert!(quiet[right + 4] > loud[right + 4] + 0.05);
        for f in [quiet, loud] {
            assert!(f[right + anatomy::HEADER..]
                .as_chunks::<STRIDE>()
                .0
                .iter()
                .any(|tip| tip[0] == 1. && tip[1] == 84.));
        }
    }

    #[test]
    fn an_overlapping_wide_dyad_gets_a_frame_for_each_grip() {
        for (first, second) in [(52., 65.), (77., 62.)] {
            SONG.with_borrow_mut(|song| {
                song.input = vec![
                    [0.001, 0.35, first, 0.7, 1., 0.7],
                    [0.003, 0.35, second, 0.7, 1., 0.7],
                ]
            });
            plan();
            for fps in [24., 30., 60., 120.] {
                assert_eq!(right_strikes(1. / fps, fps), [first as u8]);
                assert_eq!(right_strikes(0.125, fps), [second as u8]);
            }
        }
    }

    #[test]
    fn three_sustained_chord_tones_share_one_export_frame() {
        SONG.with_borrow_mut(|song| {
            song.input = vec![
                [0.022, 0.115, 74., 0.7, 1., 0.7],
                [0.040, 0.300, 84., 0.7, 1., 0.7],
                [0.062, 0.278, 77., 0.7, 1., 0.7],
            ]
        });
        plan();
        assert_eq!(right_strikes(1. / 24., 24.), [74, 84]);
        assert_eq!(right_strikes(2. / 24., 24.), [74, 77, 84]);
    }

    #[test]
    fn short_grip_stays_together_when_followed_by_a_wide_roll() {
        SONG.with_borrow_mut(|song| {
            song.input = vec![
                [0.0286, 0.0781, 55., 0.7, 1., 0.7],
                [0.0312, 0.0776, 59., 0.7, 1., 0.7],
                [0.0323, 0.0771, 77., 0.7, 1., 0.7],
                [0.0349, 0.0766, 65., 0.7, 1., 0.7],
            ]
        });
        plan();
        assert_eq!(right_strikes(3. / 60., 60.), [55, 59, 65]);
        assert_eq!(right_strikes(4. / 60., 60.), [77]);
    }
}
