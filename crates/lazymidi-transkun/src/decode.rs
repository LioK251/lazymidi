use crate::{HOP, RATE, SEGMENT, STEP, TRACKS};
use lazymidi_core::smf::{Event, EventKind, Smf};

pub(crate) struct Interval {
    pub track: usize,
    pub start: usize,
    pub end: usize,
}

pub(crate) fn intervals(scores: &[f32], frames: usize, forced: &[usize; TRACKS]) -> Vec<Interval> {
    let mut value = vec![[0.0_f32; TRACKS]; frames];
    let mut choice = vec![[0_usize; TRACKS]; frames];
    for start in (0..frames).rev() {
        let mut best = value.get(start + 1).copied().unwrap_or([0.0; TRACKS]);
        for (end, suffix) in value.iter().enumerate().skip(start + 1) {
            let at = (end * frames + start) * TRACKS;
            for k in 0..TRACKS {
                let score = scores[at + k] + suffix[k];
                if score > best[k] {
                    best[k] = score;
                    choice[start][k] = end;
                }
            }
        }
        let at = (start * frames + start) * TRACKS;
        for (k, v) in best.iter().enumerate() {
            value[start][k] = *v + scores[at + k].max(0.0);
        }
    }
    let mut path = Vec::new();
    for (k, &start) in forced.iter().enumerate() {
        let mut i = start.min(frames - 1);
        while i < frames {
            if scores[(i * frames + i) * TRACKS + k] > 0.0 {
                path.push(Interval {
                    track: k,
                    start: i,
                    end: i,
                });
            }
            let next = choice[i][k];
            if next > i {
                path.push(Interval {
                    track: k,
                    start: i,
                    end: next,
                });
                i = next;
            } else {
                i += 1;
            }
        }
    }
    path
}

fn displacement(logit: f32) -> f64 {
    // Continuous Bernoulli mean minus one half; the series avoids cancellation at zero.
    let x = f64::from(logit);
    let shift = if x.abs() < 0.01 {
        x * (1.0 / 12.0 - x * x / 720.0)
    } else {
        let magnitude = x.abs();
        (-1.0 / (-magnitude).exp_m1() - 1.0 / magnitude - 0.5).copysign(x)
    };
    (shift / 0.99).clamp(-0.5, 0.5)
}

#[derive(Debug)]
struct Note {
    start: f64,
    end: f64,
    closed: bool,
    velocity: u8,
}

pub(crate) struct Stitcher {
    pub forced: [usize; TRACKS],
    tracks: [Vec<Note>; TRACKS],
}

impl Stitcher {
    pub fn new() -> Self {
        Self {
            forced: [crate::PADDING / HOP; TRACKS],
            tracks: std::array::from_fn(|_| Vec::new()),
        }
    }

    pub fn add(&mut self, path: &[Interval], velocity: &[f32], offset: &[f32], base: f64) {
        let frame_seconds = HOP as f64 / RATE as f64;
        let last_frame = (SEGMENT as f64 / HOP as f64).round() as usize;
        let mut last_end = [0.0; TRACKS];
        self.forced.fill(0);
        for ((iv, logits), timing) in path
            .iter()
            .zip(velocity.as_chunks::<128>().0)
            .zip(offset.as_chunks::<4>().0)
        {
            let k = iv.track;
            let mut vel = 0;
            for i in 1..logits.len() {
                if logits[i] > logits[vel] {
                    vel = i;
                }
            }
            let start =
                ((iv.start as f64 + displacement(timing[0])) * frame_seconds).max(last_end[k]);
            let end = ((iv.end as f64 + displacement(timing[1])) * frame_seconds).max(start + 1e-8);
            last_end[k] = end;
            let onset = iv.start > 0 || timing[2] > 0.0;
            let closed = iv.end < last_frame || timing[3] > 0.0;
            if closed {
                self.forced[k] = iv.end.saturating_sub(STEP / HOP);
            }
            let start = (start + base).max(0.0);
            let note = Note {
                start,
                end: (end + base).max(start),
                closed,
                velocity: vel as u8,
            };
            if let Some(previous) = self.tracks[k].last_mut() {
                if note.start < previous.end {
                    if onset {
                        *previous = note;
                    } else {
                        previous.end = previous.end.max(note.end);
                        previous.closed = closed;
                    }
                    continue;
                }
            }
            if onset {
                self.tracks[k].push(note);
            }
        }
    }

    pub fn finish(self, symbols: &[i32; TRACKS]) -> Result<(Vec<u8>, usize), String> {
        // Match the original writer's 120 bpm and 960 ticks per quarter note.
        let tick = |s: f64| (1920.0 * s).round_ties_even() as u64;
        let meta = vec![
            Event {
                tick: 0,
                kind: EventKind::Meta {
                    kind: 0x51,
                    data: vec![7, 161, 32],
                },
            },
            Event {
                tick: 0,
                kind: EventKind::Meta {
                    kind: 0x58,
                    data: vec![4, 2, 24, 8],
                },
            },
        ];
        let mut music = vec![(
            0_u8,
            Event {
                tick: 0,
                kind: EventKind::Channel {
                    status: 0xc0,
                    data: vec![0],
                },
            },
        )];
        let mut note_count = 0;
        for (symbol, mut notes) in symbols.iter().zip(self.tracks) {
            if let Some(last) = notes.last_mut() {
                last.closed = true;
            }
            notes.retain(|n| n.closed);
            for (i, n) in notes.iter().enumerate() {
                let end = notes.get(i + 1).map_or(n.end, |next| next.start.min(n.end));
                if end <= n.start {
                    continue;
                }
                let control = *symbol < 0;
                let status = if control { 0xb0 } else { 0x90 };
                let key = symbol.unsigned_abs() as u8;
                let start_tick = tick(n.start);
                let end_tick = tick(end).max(start_tick + 1);
                for (at, v, order) in [(start_tick, n.velocity, 2), (end_tick, 0, 1)] {
                    music.push((
                        order,
                        Event {
                            tick: at,
                            kind: EventKind::Channel {
                                status,
                                data: vec![key, v],
                            },
                        },
                    ));
                }
                note_count += usize::from(!control);
            }
        }
        music.sort_by_key(|(rank, e)| (e.tick, *rank));
        let smf = Smf {
            format: 1,
            division: 960,
            tracks: vec![meta, music.into_iter().map(|(_, e)| e).collect()],
        };
        Ok((smf.write()?, note_count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skip_wins_ties_and_singletons_share_endpoints() {
        let mut s = vec![-1.0; 4 * 4 * TRACKS];
        s[(2 * 4) * TRACKS] = 3.0;
        s[(2 * 4 + 2) * TRACKS] = 1.0;
        s[(3 * 4 + 2) * TRACKS] = 0.0;
        let path = intervals(&s, 4, &[0; TRACKS]);
        assert_eq!(
            path.iter()
                .map(|v| (v.track, v.start, v.end))
                .collect::<Vec<_>>(),
            [(0, 0, 2), (0, 2, 2)]
        );
    }
    #[test]
    fn symmetric_subframe_offsets() {
        for x in [0.0, 0.0001, 0.1, 4.0, 1000.0] {
            assert!((displacement(x) + displacement(-x)).abs() < 1e-10);
        }
    }

    #[test]
    fn midi_keeps_sustain_and_soft_pedal_on_velocities() {
        let mut events = Stitcher::new();
        for (track, value) in [(0, 93), (1, 112)] {
            events.tracks[track].push(Note {
                start: 0.5,
                end: 1.0,
                closed: true,
                velocity: value,
            });
        }
        let mut symbols = [21; TRACKS];
        symbols[..2].copy_from_slice(&[-64, -67]);
        let (bytes, count) = events.finish(&symbols).unwrap();
        assert_eq!(count, 0);
        let controls: Vec<_> = Smf::parse(&bytes).unwrap().tracks[1]
            .iter()
            .filter_map(|e| {
                if let EventKind::Channel { status: 0xb0, data } = &e.kind {
                    Some((e.tick, data.clone()))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            controls,
            [
                (960, vec![64, 93]),
                (960, vec![67, 112]),
                (1920, vec![64, 0]),
                (1920, vec![67, 0])
            ]
        );
    }
}
