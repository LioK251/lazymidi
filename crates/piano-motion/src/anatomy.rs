//! The performance supplies key contacts. Solve rigid phalanges in three
//! dimensions so a curled pad can pass underneath a knuckle or the palm.
use crate::point::Point;
use crate::pose::{Pose, Y};

pub(super) const STRIDE: usize = 17;
pub(super) const HEADER: usize = 10;

// Joint centres to the centre of the fleshy pad, in local keyboard units.
const BONES: [[f32; 3]; 5] = [
    [1.60, 1.03, 0.81],
    [1.23, 0.78, 0.57],
    [1.34, 0.85, 0.61],
    [1.24, 0.80, 0.58],
    [1.00, 0.63, 0.48],
];

fn bones(pose: &Pose, i: usize) -> ([Point; 4], Point) {
    let pad = pose.tips[i];
    let thumb = i == 0;
    let (x, y) = (pad.x as f32, pad.y as f32);
    let (lift, roll) = (pose.lift as f32, pose.roll as f32);
    let hover = pad.hover as f32;
    let curl = pad.curl as f32;
    let [a, b, c] = BONES[i];
    let (bx, by) = if thumb {
        // The thumb opposes from the heel of the palm. Its metacarpal is
        // part of the chain, unlike the four fingers on the knuckle ridge.
        (-0.89 + (pad.root as f32 + 1.61) * 0.34, 2.01)
    } else {
        (pad.root as f32, Y[i] as f32 + 0.105)
    };
    let z = 0.26 + hover;
    let top = [1.10, 1.82, 1.97, 1.84, 1.59][i] + lift * 0.52 - roll.clamp(-0.24, 0.24) * bx;
    let pad = Point(x, y, z);
    let delta = pad - Point(bx, by, (top + curl * 0.08).max(z + 0.10));
    // Yield forward and down on a long reach, keeping the knuckles in order.
    let max = a + b + c - if thumb { 0.065 } else { 0.009 };
    let distance = delta.length();
    let d = crate::ease_limit(distance.into(), max.into(), 0.16) as f32;
    let dx = delta.0.clamp(-d * 0.985, d * 0.985);
    let yz = ((d * d - dx * dx) / (delta.1 * delta.1 + delta.2 * delta.2)).sqrt();
    let axis = Point(dx, delta.1 * yz, delta.2 * yz) * d.recip();
    let m = pad - axis * d;
    let span = (x - m.0).hypot(y - m.1);
    // A nearly vertical finger still folds toward the palm.
    let lateral = Point(0., -0.32, 1.).cross(axis).unit();
    // A little rotation of the hinge plane is visible as the hand rolls.
    let twist = if thumb {
        // The metacarpal swings outside the palm. The pad turns in as the thumb tucks.
        -1.19 + 0.49 * ((m.0 - x - 0.75) / 1.58).clamp(0., 1.) + 0.25 * roll
    } else {
        ([0., -0.080, -0.022, 0.048, 0.10][i] + 0.49 * roll)
            * (0.38 + 0.62 * (span - 1.21).clamp(0., 1.))
            - lateral.1 * 0.38 * ((1.55 - span) / 0.82).clamp(0., 1.)
    };
    let (sin, cos) = twist.sin_cos();
    let up = axis.cross(lateral) * cos + lateral * sin;

    // The distal joint bends in sympathy with the middle joint. Solve the
    // included angle first, then rotate the whole chain onto the target.
    let ratio = if thumb { 0.36 } else { 0.36 + 0.14 * curl };
    let (mut lo, mut hi) = (0_f32, 2.29_f32);
    for _ in 0..12 {
        let bend = (lo + hi) * 0.5;
        let squared = a * a
            + b * b
            + c * c
            + 2. * (a * b * bend.cos()
                + b * c * (bend * ratio).cos()
                + a * c * (bend * (1. + ratio)).cos());
        if squared > d * d {
            lo = bend;
        } else {
            hi = bend;
        }
    }
    let bend = 0.5 * (lo + hi);
    let (s1, c1) = bend.sin_cos();
    let (s2, c2) = (bend * (1. + ratio)).sin_cos();
    let angle = (b * s1 + c * s2).atan2(a + b * c1 + c * c2);
    let (s, t) = angle.sin_cos();
    let proximal = axis * t + up * s;
    let middle = axis * (t * c1 + s * s1) + up * (s * c1 - t * s1);
    let p = m + proximal * a;
    // Keep the solved hinge axis even when two phalanges straighten into one line.
    ([m, p, p + middle * b, pad], up.cross(axis))
}

pub(super) fn write(hand: &Pose, side: f64, elbow: (f64, f64), out: &mut [f64]) {
    let turn = hand.turn;
    let (s, c) = turn.sin_cos();
    let wy = 3.22 - 0.24 * hand.lift;
    // The wrist yields toward the elbow, while the pads remain locked to the keys.
    let aim = (-elbow.0 - wy * s).atan2(elbow.1 - wy * c);
    let wx = hand.wrist - 0.42 * hand.roll + 0.63 * (turn - aim).sin();
    // Let the heel follow the thumb side of an open hand, even across the body.
    let pad = hand.tips[0];
    let excess = c * (wx - pad.x) - s * (wy - pad.y) - 3.27;
    let wx = wx - 0.40 * (excess + excess.hypot(0.33));
    let reach = c * wx - s * wy - elbow.0;
    let depth = elbow.1 - s * wx - c * wy;
    // Keep the sleeve aimed at the same elbow through a long crossing.
    // The wrist joint below limits the bend relative to the palm.
    let forearm = reach.atan2(depth);
    let bend = forearm - turn;
    let arm = turn + bend / (1. + (bend / 0.70).powi(4)).sqrt().sqrt();
    out[..HEADER].copy_from_slice(&[
        side, hand.x, hand.y, turn, hand.lift, hand.rest, wx, wy, arm, forearm,
    ]);
    let (fingers, _) = out[HEADER..].as_chunks_mut::<STRIDE>();
    for (i, dst) in fingers.iter_mut().enumerate() {
        let tip = &hand.tips[i];
        dst[0] = tip.weight;
        dst[1] = f64::from(tip.pitch);
        let (joints, across) = bones(hand, i);
        let (points, _) = dst[2..].as_chunks_mut::<3>();
        for (slot, Point(x, y, z)) in points.iter_mut().zip(joints.into_iter().chain([across])) {
            *slot = [f64::from(x), f64::from(y), f64::from(z)];
        }
        dst[11] = tip.x;
        dst[12] = tip.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fingering, pose, Note};

    #[test]
    fn outer_knuckles_stay_on_the_palm_as_the_little_finger_opens_and_returns() {
        for side in [-1., 1.] {
            let notes: Vec<_> = [
                (0., 0),
                (0., 4),
                (0., 7),
                (0., 9),
                (0., 11),
                (0.36, 12),
                (0.65, 11),
                (0.94, 12),
            ]
            .map(|(start, step)| Note {
                pitch: (60. + side * step as f64) as u8,
                start,
                end: if step == 9 { 1.25 } else { start + 0.16 },
                velocity: 0.82,
            })
            .into_iter()
            .collect();
            let events = fingering::plan(&notes, side, &[]);
            for frame in 0..150 {
                let hand = pose::sample(
                    &events,
                    &[],
                    side,
                    frame as f64 / 120.,
                    (5., 26., 0.),
                    false,
                );
                let mut out = [0.; HEADER + 5 * STRIDE];
                write(&hand, side, (0., 11.), &mut out);
                let joints = out[HEADER..].as_chunks::<STRIDE>().0;
                for pair in joints[1..].windows(2) {
                    let gap = pair[1][2] - pair[0][2];
                    assert!(
                        (0.59..0.94).contains(&gap),
                        "frame {frame}, knuckle gap {gap}"
                    );
                }
                let setback = joints[4][3] - joints[3][3];
                assert!(
                    (0.08..0.49).contains(&setback),
                    "frame {frame}, setback {setback}"
                );
                let thumb = &joints[0];
                assert!(
                    thumb[7] < joints[1][4] + 0.15,
                    "thumb rises above index at {frame}"
                );
            }
        }
    }

    #[test]
    fn a_bent_pad_never_changes_the_phalanx_lengths() {
        for root in 48..60 {
            let notes: Vec<_> = [0, 4, 7, 12, 16, 19]
                .into_iter()
                .enumerate()
                .map(|(i, step)| {
                    let start = if i < 4 { 0.2 } else { i as f64 * 0.09 };
                    Note {
                        pitch: root + step,
                        start,
                        end: start + 0.12,
                        velocity: 0.95,
                    }
                })
                .collect();
            for side in [-1., 1.] {
                let events = fingering::plan(&notes, side, &[]);
                for frame in 0..60 {
                    let h = pose::sample(
                        &events,
                        &[],
                        side,
                        frame as f64 / 60.,
                        (4.9, 26., 0.11),
                        false,
                    );
                    for (f, lens) in BONES.iter().enumerate() {
                        let (points, across) = bones(&h, f);
                        assert!((across.length() - 1.).abs() < 0.001);
                        for (segment, len) in points.windows(2).zip(lens) {
                            assert!(across.dot(segment[1] - segment[0]).abs() < 0.001);
                            let length = (segment[1] - segment[0]).length();
                            assert!(
                                (length - len).abs() < 0.002,
                                "{f}: {points:?}, length {length} expected {len}"
                            );
                        }
                        assert_eq!(points[3].0, h.tips[f].x as f32);
                        assert_eq!(points[3].1, h.tips[f].y as f32);
                    }
                }
            }
        }
    }

    #[test]
    fn the_knuckle_follows_a_long_black_key_reach_without_collapsing() {
        let note = Note {
            pitch: 61,
            start: 0.,
            end: 1.,
            velocity: 0.8,
        };
        let events = fingering::plan(&[note], 1., &[]);
        let mut hand = pose::sample(&events, &[], 1., 0., (5., 26., 0.), false);
        let finger = &mut hand.tips[2];
        finger.root = -0.55;
        finger.hover = 0.25;
        finger.x = -1.85;
        finger.y = -2.41;
        let ([base, _, _, pad], _) = bones(&hand, 2);
        assert!(base.2 > 1.65 && base.1 < Y[2] as f32, "{base:?}");
        assert_eq!((pad.0, pad.1), (-1.85, -2.41));
    }

    #[test]
    fn waiting_fingers_hover_over_the_keys_with_a_shallow_knuckle_arch() {
        let notes = [0., 8.].map(|start| Note {
            pitch: 60,
            start,
            end: start + 0.3,
            velocity: 0.6,
        });
        for side in [-1., 1.] {
            let events = fingering::plan(&notes, side, &[]);
            for time in std::iter::once(-1.5).chain((60..420).map(|frame| frame as f64 / 60.)) {
                let hand = pose::sample(&events, &[], side, time, (5., 26., 0.), false);
                let mut out = [0.; HEADER + 5 * STRIDE];
                write(&hand, side, (0., 11.1), &mut out);
                let (s, c) = out[3].sin_cos();
                let index = &out[HEADER + STRIDE..];
                let pinky = &out[HEADER + 4 * STRIDE..];
                assert!((index[4] - pinky[4]).abs() < 0.52);
                for f in out[HEADER..].as_chunks::<STRIDE>().0 {
                    let depth = out[2] + pose::size(0.) * (s * f[11] + c * f[12]);
                    assert!((0.8..5.).contains(&depth), "idle depth {depth}");
                    assert_eq!(f[0], 0.);
                    assert!((0.53..1.06).contains(&f[13]), "idle height {}", f[13]);
                    // Leave the nail visible above the pad in the normal inclined view.
                    assert!(f[9] - f[12] > 0.15, "hooked distal joint {f:?}");
                }
            }
        }
    }

    #[test]
    fn a_crossed_forearm_points_at_its_own_elbow_without_bending_the_palm() {
        for (side, pitch) in [(-1., 100), (1., 24)] {
            let notes = [Note {
                pitch,
                start: 0.,
                end: 1.2,
                velocity: 0.7,
            }];
            let events = fingering::plan(&notes, side, &[]);
            let mut parts = [vec![], vec![]];
            let i = usize::from(side > 0.);
            parts[i] = events;
            for camera @ (h, focus, slope) in [(5., 26., 0.), (4.6, 20., 0.12)] {
                let hand = pose::sample(&parts[i], &[], side, 0.42, camera, true);
                let x = pose::elbows(&parts, 0.42)[i];
                let size = pose::size(slope);
                let elbow = (
                    (x + (x - focus) * slope - hand.x) * side / size,
                    crate::ELBOW_DEPTH + (h - hand.y) / size,
                );
                let mut out = [0.; HEADER + 5 * STRIDE];
                write(&hand, side, elbow, &mut out);
                let (s, c) = hand.turn.sin_cos();
                let (wx, wy, cuff, forearm) = (out[6], out[7], out[8], out[9]);
                let depth = elbow.1 - s * wx - c * wy;
                let end = c * wx - s * wy - depth * forearm.tan();
                assert!((end - elbow.0).abs() < 1e-6, "missed by {}", end - elbow.0);
                assert!((cuff - hand.turn).abs() <= 0.70);
                let pressed = out[HEADER..]
                    .as_chunks::<STRIDE>()
                    .0
                    .iter()
                    .find(|tip| tip[0] == 1.)
                    .unwrap();
                assert_eq!(pressed[1], f64::from(pitch));
            }
        }
    }

    #[test]
    fn the_wrist_follows_the_thumb_across_an_octave_chord() {
        let note = |pitch| Note {
            pitch,
            start: 0.,
            end: 0.6,
            velocity: 0.85,
        };
        for side in [-1., 1.] {
            for root in 48..60 {
                let chord = [0, 4, 7, 12].map(|i| note(root + i));
                let opposite = [note(if side < 0. { root - 5 } else { root + 17 })];
                let events = fingering::plan(&chord, side, &opposite);
                let other = fingering::plan(&opposite, -side, &chord);
                let hand = pose::sample(&events, &other, side, 0.08, (5., 26., 0.10), true);
                let mut out = [0.; HEADER + 5 * STRIDE];
                write(&hand, side, (12., 11.1), &mut out);
                let (s, c) = out[3].sin_cos();
                let thumb = hand.tips[0];
                assert_eq!(thumb.weight, 1.);
                let span = 1.26 * (c * (out[6] - thumb.x) - s * (out[7] - thumb.y));
                assert!(span < 4.8, "root {root}, side {side}, span {span}");
            }
        }
    }

    #[test]
    fn accents_lift_the_wrist_and_return_to_the_same_key() {
        let at = |velocity, t| {
            let notes = [Note {
                pitch: 60,
                start: 1.,
                end: 2.,
                velocity,
            }];
            let events = fingering::plan(&notes, 1., &[]);
            let hand = pose::sample(&events, &[], 1., t, (5., 26., 0.), false);
            let mut out = [0.; HEADER + 5 * STRIDE];
            write(&hand, 1., (0., 11.1), &mut out);
            assert!(out.iter().all(|v| v.is_finite()));
            let f = events[0].keys.iter().position(Option::is_some).unwrap();
            let digit = &out[HEADER + f * STRIDE..];
            let (s, c) = hand.turn.sin_cos();
            (
                hand.lift,
                hand.x + pose::size(0.) * (digit[11] * c - digit[12] * s),
                digit[0],
            )
        };
        assert!(at(1., 0.91).0 > at(0.2, 0.91).0 + 0.25);
        assert!(at(1., 1.13).0 > at(1., 1.).0);
        for v in [0.2, 1.] {
            for t in [1., 1.02, 1.13, 1.38] {
                let (_, x, press) = at(v, t);
                assert!((x - crate::key(60)).abs() < 1e-8);
                assert_eq!(press, 1.);
            }
        }
    }
}
