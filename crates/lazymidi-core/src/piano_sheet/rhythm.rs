use super::{Change, Played, Track, DIV};
use std::collections::{BTreeMap, BTreeSet};

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len() % 2 == 1 {
        values[middle]
    } else {
        (values[middle - 1] + values[middle]) * 0.5
    }
}

pub(super) fn assign_hands(
    notes: &mut [Played],
    tracks: &[Track],
    selection: &[usize],
    split: u8,
) -> bool {
    let mut hand = BTreeMap::new();
    for &track in selection {
        let name = tracks[track].name.to_lowercase();
        let mut words = name.split(|c: char| !c.is_alphanumeric() && c != '_');
        if words.clone().any(|w| matches!(w, "left" | "lh")) {
            hand.insert(track, 1);
        } else if words.any(|w| matches!(w, "right" | "rh")) {
            hand.insert(track, 0);
        }
    }
    if hand.is_empty()
        && split == 60
        && selection.len() == 2
        && selection.iter().all(|&t| tracks[t].piano)
    {
        let centers: Vec<_> = selection
            .iter()
            .filter_map(|&id| {
                let values: Vec<_> = notes
                    .iter()
                    .filter(|n| n.track == id)
                    .map(|n| f64::from(n.pitch))
                    .collect();
                if values.is_empty() {
                    None
                } else {
                    Some((id, median(values)))
                }
            })
            .collect();
        if centers.len() == 2 && (centers[0].1 - centers[1].1).abs() >= 12.0 {
            hand.insert(centers[0].0, usize::from(centers[0].1 < centers[1].1));
            hand.insert(centers[1].0, usize::from(centers[0].1 > centers[1].1));
        }
    }
    for note in notes {
        note.hand = hand
            .get(&note.track)
            .copied()
            .unwrap_or(usize::from(note.pitch < split));
    }
    hand.is_empty() && split == 60 && selection.len() == 1 && tracks[selection[0]].piano
}

type Timing = (f64, Vec<(f64, f64)>);

pub(super) fn fit_performance(
    notes: &mut [Played],
    marks: &BTreeMap<u64, Change>,
    detail: i32,
) -> Option<Timing> {
    if marks.iter().any(|(&tick, m)| {
        m.key.is_some()
            || m.tempo.is_some_and(|bpm| (bpm - 120.).abs() > 1e-9)
            || (tick != 0 && m.meter.is_some())
    }) {
        return None;
    }
    let mut all: Vec<_> = notes.iter().map(|n| n.start).collect();
    all.sort_unstable_by(f64::total_cmp);
    all.dedup();
    let mut onsets: Vec<f64> = Vec::new();
    for start in all {
        if onsets
            .last()
            .is_none_or(|&previous| start - previous > 0.08)
        {
            onsets.push(start);
        }
    }
    if onsets.len() < 16 {
        return None;
    }
    let gaps: Vec<_> = onsets.windows(2).map(|p| p[1] - p[0]).collect();
    let candidates: Vec<_> = gaps
        .iter()
        .copied()
        .filter_map(|mut gap| {
            if !(0.16..=3.0).contains(&gap) {
                return None;
            }
            while gap < 0.75 {
                gap *= 2.;
            }
            while gap >= 1.5 {
                gap *= 0.5;
            }
            Some(gap)
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let mut quarter = median(candidates);
    let error = |x: f64| (x - x.round_ties_even()).abs();
    let aligned: Vec<_> = gaps
        .iter()
        .copied()
        .filter(|g| error(g / quarter * 4.) < 0.2)
        .collect();
    let intervals: f64 = aligned
        .iter()
        .map(|g| (g / quarter * 4.).round_ties_even() / 4.)
        .sum();
    if intervals > 0. {
        quarter = aligned.iter().sum::<f64>() / intervals;
    }
    let original = [8., 6.]
        .into_iter()
        .map(|d| median(onsets.iter().map(|s| error((s - onsets[0]) * d)).collect()))
        .fold(f64::INFINITY, f64::min);
    let fitted: Vec<_> = gaps.iter().map(|g| error(g / quarter * 4.)).collect();
    if original < 0.15
        || (fitted.iter().filter(|&&v| v < 0.2).count() as f64) < fitted.len() as f64 * 0.85
    {
        return None;
    }
    let fitted_med = median(fitted);
    if fitted_med > 0.08
        || fitted_med >= median(gaps.iter().map(|g| error(g * 4.)).collect()) * 0.65
    {
        return None;
    }
    let detail = f64::from(detail);
    let mut beats = vec![0.0];
    for gap in gaps {
        beats.push(
            beats.last().unwrap() + (gap / quarter * detail).round_ties_even().max(1.) / detail,
        );
    }
    for note in notes {
        let index = onsets.partition_point(|&s| s <= note.start) - 1;
        note.end = beats[index] + (note.end - note.start) / quarter;
        note.start = beats[index];
    }
    Some((
        120. / quarter,
        beats
            .into_iter()
            .zip(onsets.into_iter().map(|s| s * 0.5))
            .collect(),
    ))
}

#[derive(Clone, Debug)]
pub(super) struct Slot {
    pub start: i32,
    pub end: i32,
    pub pitches: Vec<u8>,
    pub short: bool,
}

fn align_chords(notes: &mut [Played], hand: usize) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, note) in notes.iter().enumerate().filter(|(_, n)| n.hand == hand) {
        let append = groups.last().is_some_and(|g| {
            note.start - notes[g[0]].start <= 0.08
                && g.iter().all(|&j| notes[j].pitch != note.pitch)
                && g.iter()
                    .map(|&j| notes[j].end)
                    .fold(f64::INFINITY, f64::min)
                    - note.start
                    >= 0.5
                        * g.iter()
                            .map(|&j| notes[j].end - notes[j].start)
                            .fold(note.end - note.start, f64::min)
        });
        if !append {
            groups.push(Vec::new());
        }
        groups.last_mut().unwrap().push(i);
    }
    for group in groups.iter().filter(|g| g.len() > 1) {
        let start = median(group.iter().map(|&i| notes[i].start).collect());
        let mut releases = group.clone();
        releases.sort_unstable_by(|&a, &b| notes[a].end.total_cmp(&notes[b].end));
        let mut i = 0;
        while i < releases.len() {
            let end = notes[releases[i]].end;
            let count = releases[i..].partition_point(|&j| notes[j].end - end <= 0.08);
            let cluster = &releases[i..i + count];
            let end = median(cluster.iter().map(|&j| notes[j].end).collect());
            for &j in cluster {
                notes[j].start = start;
                notes[j].end = end;
            }
            i += count;
        }
    }
    groups
}

pub(super) fn quantize(
    notes: &mut [Played],
    detail: i32,
    split_chords: bool,
    performance: bool,
) -> [Vec<Slot>; 2] {
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    let right = align_chords(notes, 0);
    align_chords(notes, 1);
    if split_chords {
        let mut bass: Vec<_> = notes
            .iter()
            .filter(|n| n.hand == 1)
            .map(|n| (n.start, n.end))
            .collect();
        bass.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut first = 0;
        let mut held: f64 = 0.;
        for mut group in right {
            let start = notes[group[0]].start;
            while first < bass.len() && bass[first].0 <= start {
                held = held.max(bass[first].1);
                first += 1;
            }
            group.sort_unstable_by_key(|&i| notes[i].pitch);
            if group.len() < 2 || held > start + 0.08 || notes[group[0]].pitch > 64 {
                continue;
            }
            let gap = |i: usize| notes[group[i]].pitch - notes[group[i - 1]].pitch;
            let mut cut = 1;
            if group.len() >= 3 && gap(2) > gap(1) {
                cut = 2;
            }
            if gap(cut) >= 4 && notes[group[cut - 1]].pitch <= 67 {
                for &i in &group[..cut] {
                    notes[i].hand = 1;
                }
            }
        }
    }
    std::array::from_fn(|hand| {
        let mut offsets = BTreeMap::<i32, Vec<f64>>::new();
        for n in notes.iter().filter(|n| n.hand == hand) {
            offsets
                .entry(n.start.floor() as i32)
                .or_default()
                .push(n.start.fract());
        }
        let mut divisors = BTreeMap::new();
        for (beat, mut offsets) in offsets {
            offsets.sort_unstable_by(f64::total_cmp);
            offsets.dedup();
            let triplet = if detail == 8 { 6 } else { 3 };
            let err =
                |x: f64, d: i32| (x - (x * f64::from(d)).round_ties_even() / f64::from(d)).abs();
            let error = |d| offsets.iter().map(|&x| err(x, d)).sum::<f64>();
            let offbeats: BTreeSet<_> = offsets
                .iter()
                .copied()
                .filter(|&x| err(x, triplet) < 0.06 && err(x, detail) > 0.025)
                .map(|x| (x * f64::from(triplet)).round_ties_even() as i32)
                .filter(|&p| p > 0 && p < triplet)
                .collect();
            divisors.insert(
                beat,
                if offbeats.len() >= 2 && error(triplet) < error(detail) * 0.55 {
                    triplet
                } else {
                    detail
                },
            );
        }
        let mut attacks = BTreeMap::<i32, Vec<(&Played, i32)>>::new();
        for note in notes.iter().filter(|n| n.hand == hand) {
            let divisor = divisors[&(note.start.floor() as i32)];
            let start =
                (note.start * f64::from(divisor)).round_ties_even() as i32 * (DIV / divisor);
            attacks.entry(start).or_default().push((note, divisor));
        }
        let mut result = BTreeMap::<(i32, i32), Slot>::new();
        let mut iter = attacks.into_iter().peekable();
        while let Some((start, notes)) = iter.next() {
            let next = iter.peek().map(|(t, _)| *t);
            for (note, divisor) in notes {
                let mut end = ((note.end * f64::from(divisor)).round_ties_even() as i32
                    * (DIV / divisor))
                    .max(start + DIV / divisor);
                let mut short = false;
                if let Some(next) = next.filter(|&t| {
                    performance
                        && t - start <= DIV
                        && note.end <= f64::from(t) / f64::from(DIV) + 0.12
                }) {
                    end = next;
                    short =
                        (note.end - note.start) * f64::from(DIV) < f64::from(next - start) * 0.5;
                }
                let slot = result.entry((start, end)).or_insert_with(|| Slot {
                    start,
                    end,
                    pitches: Vec::new(),
                    short: true,
                });
                slot.pitches.push(note.pitch);
                slot.short &= short;
            }
        }
        result
            .into_values()
            .map(|mut s| {
                s.pitches.sort_unstable();
                s.pitches.dedup();
                s
            })
            .collect()
    })
}

pub(super) fn estimate_key(staves: &[Vec<Slot>; 2]) -> Option<(i8, bool)> {
    // Aarden–Essen major/minor pitch-class frequencies, correlated with sounding duration.
    let profiles = [
        [
            17.7661, 0.145624, 14.9265, 0.160186, 19.8049, 11.3587, 0.291248, 22.062, 0.145624,
            8.15494, 0.232998, 4.95122,
        ],
        [
            18.2648, 0.737619, 14.0499, 16.8599, 0.702494, 14.4362, 0.702494, 18.6161, 4.56621,
            1.93186, 7.37619, 1.75623,
        ],
    ];
    let mut histogram = [0.0; 12];
    for slot in staves.iter().flatten() {
        for pitch in &slot.pitches {
            histogram[usize::from(pitch % 12)] += f64::from(slot.end - slot.start);
        }
    }
    if histogram.iter().filter(|&&x| x > 0.).count() < 3 {
        return None;
    }
    let mean = histogram.iter().sum::<f64>() / 12.;
    let mut best = f64::NEG_INFINITY;
    let mut chosen = (0, false);
    for (mode, profile) in profiles.iter().enumerate() {
        let avg = profile.iter().sum::<f64>() / 12.;
        let scale = profile
            .iter()
            .map(|x| (x - avg).powi(2))
            .sum::<f64>()
            .sqrt();
        for tonic in 0..12 {
            let correlation = (0..12)
                .map(|i| (histogram[(i + tonic) % 12] - mean) * (profile[i] - avg))
                .sum::<f64>()
                / scale;
            if correlation > best {
                let fifths = if mode == 0 {
                    [0, 7, 2, -3, 4, -1, 6, 1, -4, 3, -2, 5][tonic]
                } else {
                    [-3, 4, -1, -6, 1, -4, 3, -2, 5, 0, -5, 2][tonic]
                };
                chosen = (fifths, mode == 1);
                best = correlation;
            }
        }
    }
    Some(chosen)
}
