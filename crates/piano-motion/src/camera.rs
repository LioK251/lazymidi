use crate::{key, Note};

type Range = (f64, f64);
const EMPTY: Range = (52., 0.);

fn include((l, r): Range, (a, b): Range) -> Range {
    (l.min(a), r.max(b))
}

#[derive(Default)]
pub(super) struct Path {
    step: f64,
    views: Vec<Shot>,
}

#[derive(Clone, Copy)]
struct Shot {
    center: f64,
    spread: f64,
    lead: f64,
    strength: f64,
}

impl Shot {
    fn fit(self, base: f64) -> (f64, f64) {
        let span = (base * (0.84 + 0.28 * self.strength))
            .max(self.spread + 9. + 3.5 * self.strength)
            .clamp(16.5, 52.);
        // Keep room for fingertips and the projected key fronts on both sides.
        let room = ((span - self.spread) * 0.5 - 4.).max(0.);
        let aim = self.center + self.lead.clamp(-room, room);
        (aim.clamp(span * 0.5, 52. - span * 0.5), span)
    }
}

impl Path {
    pub fn new(notes: impl Iterator<Item = Note> + Clone) -> Self {
        let duration = notes.clone().map(|n| n.end).fold(0., f64::max);
        // Bound memory even for corrupt files with extreme end times.
        let step = (duration / 120_000.).max(0.2);
        let len = 1 + (duration / step) as usize;
        let mut bins = vec![EMPTY; len];
        let mut attacks = vec![0_f64; len];
        let mut covered = [0; 109];
        for n in notes {
            let x = key(n.pitch);
            let until = &mut covered[n.pitch as usize];
            let onset = (n.start / step) as usize;
            attacks[onset] = attacks[onset].max(n.velocity);
            let start = (*until).max(onset);
            let end = 1 + (n.end / step) as usize;
            if end > start {
                for bin in &mut bins[start..end] {
                    *bin = include(*bin, (x, x));
                }
                *until = end;
            }
        }
        Self {
            step,
            views: smooth(&bins, &attacks),
        }
    }

    pub fn at(&self, t: f64, aspect: f64) -> (f64, f64) {
        let path = &self.views;
        if path.is_empty() {
            return (26., 52.);
        }
        let time = (t / self.step).clamp(0., (path.len() - 1) as f64);
        let u = time.fract();
        let v = 1. - u;
        // Cubic B-spline keeps pan and zoom velocities and accelerations continuous.
        let weights = [
            v * v * v,
            4. - 6. * u * u + 3. * u * u * u,
            4. - 6. * v * v + 3. * v * v * v,
            u * u * u,
        ];
        let base = (11.5 + 9.8 * aspect).max(17.);
        let (mut center, mut span) = (0., 0.);
        // Combine the spline and smoothing weights so each shot is fitted just once.
        let kernel = [
            0., 0., 0., 1., 4., 9., 15., 20., 22., 20., 15., 9., 4., 1., 0., 0., 0.,
        ];
        for (k, taps) in kernel.windows(4).enumerate() {
            let w = taps
                .iter()
                .rev()
                .zip(weights)
                .map(|(g, b)| g * b)
                .sum::<f64>();
            let i = (time as usize + k).saturating_sub(6).min(path.len() - 1);
            let (aim, width) = path[i].fit(base);
            center += aim * w;
            span += width * w;
        }
        (center / 720., span / 720.)
    }
}

fn smooth(bins: &[Range], attacks: &[f64]) -> Vec<Shot> {
    let Some(first) = bins.iter().position(|&r| r != EMPTY) else {
        return vec![];
    };
    let mut last = Shot {
        center: (bins[first].0 + bins[first].1) * 0.5,
        spread: bins[first].1 - bins[first].0,
        lead: 0.,
        strength: attacks[first],
    };
    // All contributors to a frame include its sounding keys, even after smoothing.
    // Look further ahead than behind and keep the last shot through silence.
    (0..bins.len())
        .map(|i| {
            let range = bins[i.saturating_sub(7)..(i + 10).min(bins.len())]
                .iter()
                .copied()
                .fold(EMPTY, include);
            if range == EMPTY {
                return last;
            }
            let center = (range.0 + range.1) * 0.5;
            let spread = range.1 - range.0;
            // Follow the upcoming phrase inside the wider range occupied by both hands.
            let local = bins[i.saturating_sub(1)..(i + 4).min(bins.len())]
                .iter()
                .copied()
                .fold(EMPTY, include);
            let lead = if local == EMPTY || spread < 3. {
                0.
            } else {
                0.45 * ((local.0 + local.1) * 0.5 - center)
            };
            let nearby = &attacks[i.saturating_sub(3)..(i + 6).min(bins.len())];
            let count = nearby.iter().filter(|&&v| v > 0.).count();
            let strength = if count == 0 {
                last.strength
            } else {
                nearby.iter().sum::<f64>() / count as f64
            };
            last = Shot {
                center,
                spread,
                lead,
                strength,
            };
            last
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, end: f64, pitch: u8) -> Note {
        Note {
            start,
            end,
            pitch,
            velocity: 1.,
        }
    }

    #[test]
    fn anticipates_leaps_without_cutting_held_keys_or_jumping_on_seek() {
        let path = Path::new([note(0., 5., 28), note(4., 9., 98)].into_iter());
        let shot = |t| path.at(t, 9. / 16.);
        assert!(shot(3.).1 > shot(0.).1);
        assert!(shot(4.).0 - shot(4.).1 / 2. < key(28));
        assert!(shot(4.).0 + shot(4.).1 / 2. > key(98));
        let mut last = shot(0.);
        let mut velocity = 0.;
        for i in 1..540 {
            let now = shot(i as f64 / 60.);
            let delta = now.0 - last.0;
            assert!(
                delta.abs() < 0.46 && (delta - velocity).abs() < 0.018,
                "{i}: {delta} {velocity}"
            );
            assert!((now.1 - last.1).abs() < 0.85);
            velocity = delta;
            last = now;
        }
        assert!(shot(3.).1 > shot(0.).1);
    }

    #[test]
    fn pans_with_an_arpeggio_without_zooming_on_every_turn() {
        let notes: Vec<_> = [60, 64, 67, 72, 76, 79, 76, 72, 67, 64]
            .into_iter()
            .cycle()
            .take(60)
            .enumerate()
            .map(|(i, pitch)| {
                let t = i as f64 * 0.2;
                note(t, t + 0.16, pitch)
            })
            .collect();
        let path = Path::new(notes.iter().copied());
        for aspect in [9. / 16., 1., 16. / 9.] {
            let (lo, span) = path.at(3.8, aspect);
            let (hi, _) = path.at(4.8, aspect);
            assert!((0.4..2.5).contains(&(hi - lo)), "{lo}, {hi}");
            let mut previous = lo;
            for frame in 229..480 {
                let t = frame as f64 / 60.;
                let (focus, width) = path.at(t, aspect);
                assert!((width - span).abs() < 1e-9);
                assert!((focus - previous).abs() < 0.08);
                for n in notes.iter().filter(|n| n.start <= t && t <= n.end) {
                    assert!((focus - key(n.pitch)).abs() + 4. <= width * 0.5);
                }
                previous = focus;
            }
        }
    }

    #[test]
    fn opens_out_on_a_crescendo_and_holds_through_silence() {
        let notes = (0..80).map(|i| {
            let t = 6. + i as f64 / 10.;
            Note {
                velocity: if i < 40 { 0.2 } else { 0.95 },
                ..note(t, t + 0.09, 60)
            }
        });
        let path = Path::new(notes);
        let shot = |t| path.at(t, 16. / 9.);
        let soft = shot(7.);
        let loud = shot(12.);
        assert!(loud.1 > soft.1 + 4.);
        let mut previous = shot(0.);
        for frame in 1..840 {
            let now = shot(frame as f64 / 60.);
            assert!((now.0 - key(60)).abs() < 1e-10);
            assert!((now.1 - previous.1).abs() < 0.1);
            assert!(now.1 >= previous.1 - 1e-10);
            previous = now;
        }
        assert_eq!(shot(7.), soft);
        assert!((shot(0.).1 - soft.1).abs() < 1e-10);
    }

    #[test]
    fn trill_stays_still_and_empty_tracks_show_full_view() {
        let notes = (0..80).map(|i| note(i as f64 / 10., i as f64 / 10. + 0.09, 60 + i % 2));
        let path = Path::new(notes);
        for i in 0..480 {
            assert!((path.at(i as f64 / 60., 1.).0 - 23.75).abs() < 1e-10);
        }
        assert_eq!(Path::default().at(1., 1.), (26., 52.));
    }
}
