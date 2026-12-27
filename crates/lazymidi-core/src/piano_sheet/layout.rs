use super::{rhythm::Slot, Change, DIV, MAX_MEASURES};
use std::collections::BTreeMap;

pub(super) struct Bar {
    pub start: i32,
    pub end: i32,
    pub meter: (u8, u8),
    pub hands: [Vec<Vec<Piece>>; 2],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Duration {
    pub name: &'static str,
    pub dots: u8,
    pub triplet: bool,
    pub beams: u8,
    pub units: i32,
}

const TYPES: [(&str, i32, u8); 12] = [
    ("maxima", 32 * DIV, 0),
    ("long", 16 * DIV, 0),
    ("breve", 8 * DIV, 0),
    ("whole", 4 * DIV, 0),
    ("half", 2 * DIV, 0),
    ("quarter", DIV, 0),
    ("eighth", DIV / 2, 1),
    ("16th", DIV / 4, 2),
    ("32nd", DIV / 8, 3),
    ("64th", DIV / 16, 4),
    ("128th", DIV / 32, 5),
    ("256th", DIV / 64, 6),
];

pub(super) struct Piece {
    pub start: i32,
    pub duration: Duration,
    pub index: Option<usize>,
    pub tied_in: bool,
    pub tied_out: bool,
    pub hide: bool,
    pub full_rest: bool,
    pub up: bool,
    pub beams: [Option<&'static str>; 6],
    pub tuplet_start: bool,
    pub tuplet_end: bool,
    pub tuplet_beamed: bool,
}
impl Piece {
    pub fn end(&self) -> i32 {
        self.start + self.duration.units
    }
}

fn lengths() -> Vec<Duration> {
    let mut all = BTreeMap::new();
    for (name, base, beams) in TYPES {
        for dots in 0..=2 {
            let den = 1 << dots;
            if base % den != 0 {
                continue;
            }
            let units = base * (2 * den - 1) / den;
            all.insert(
                units,
                Duration {
                    name,
                    units,
                    dots,
                    beams,
                    triplet: false,
                },
            );
        }
    }
    for (name, base, beams) in TYPES {
        let units = base * 2 / 3;
        all.entry(units).or_insert(Duration {
            name,
            units,
            dots: 0,
            beams,
            triplet: true,
        });
    }
    all.into_values().rev().collect()
}

#[derive(Clone, Copy)]
struct Grid<'a> {
    types: &'a [Duration],
    start: i32,
    pulse: i32,
}

fn decompose(start: i32, end: i32, grid: Grid, rest: bool, mut push: impl FnMut(i32, Duration)) {
    let mut pos = start;
    while pos < end {
        let remaining = end - pos;
        let at = pos - grid.start;
        let next_beat = grid.pulse - at.rem_euclid(grid.pulse);
        // Show where the beat falls across a syncopation, including dotted beats in 6/8.
        let cap = if next_beat < remaining && next_beat < grid.pulse {
            next_beat
        } else if rest && remaining > grid.pulse {
            if at % (2 * grid.pulse) == 0 && remaining >= 2 * grid.pulse {
                2 * grid.pulse
            } else {
                grid.pulse
            }
        } else if at % grid.pulse == 0
            && remaining > grid.pulse
            && remaining % grid.pulse != 0
            && !grid
                .types
                .iter()
                .any(|d| d.units == remaining && !d.triplet)
        {
            remaining / grid.pulse * grid.pulse
        } else {
            remaining
        };
        let exact = grid.types.iter().find(|d| d.units == cap);
        let candidate = exact.or_else(|| {
            grid.types
                .iter()
                .find(|d| d.units <= cap && cap - d.units != 1 && (cap % 3 != 0 || !d.triplet))
        });
        let mut duration = candidate.copied().unwrap_or(Duration {
            name: "256th",
            units: 1,
            dots: 0,
            beams: 6,
            triplet: true,
        });
        if duration.units > remaining {
            duration.units = remaining;
        }
        push(pos, duration);
        pos += duration.units;
    }
}

#[derive(Clone, Copy)]
struct Span {
    index: usize,
    start: i32,
    end: i32,
}

fn piece(start: i32, duration: Duration, index: Option<usize>) -> Piece {
    Piece {
        start,
        duration,
        index,
        tied_in: false,
        tied_out: false,
        hide: false,
        full_rest: false,
        up: true,
        beams: [None; 6],
        tuplet_start: false,
        tuplet_end: false,
        tuplet_beamed: false,
    }
}

fn rest(start: i32, end: i32, whole: bool, hide: bool, grid: Grid, voice: &mut Vec<Piece>) {
    if end <= start {
        return;
    }
    if whole {
        let mut p = piece(
            start,
            Duration {
                name: "whole",
                dots: 0,
                beams: 0,
                triplet: false,
                units: end - start,
            },
            None,
        );
        p.full_rest = true;
        p.hide = hide;
        voice.push(p);
    } else {
        decompose(start, end, grid, true, |pos, length| {
            let mut p = piece(pos, length, None);
            p.hide = hide;
            voice.push(p);
        });
    }
}

fn pitch_range(pieces: &[Piece], slots: &[Slot]) -> Option<(u8, u8)> {
    let mut notes = pieces
        .iter()
        .filter_map(|p| p.index)
        .flat_map(|i| slots[i].pitches.iter().copied());
    let first = notes.next()?;
    Some(notes.fold((first, first), |(lo, hi), n| (lo.min(n), hi.max(n))))
}

fn notation_marks(voices: &mut [Vec<Piece>], slots: &[Slot], grid: Grid, hand: usize) {
    let bar_start = grid.start;
    let mut groups = Vec::new();
    for (v, voice) in voices.iter_mut().enumerate() {
        let mut begin = 0;
        while begin < voice.len() {
            if voice[begin].index.is_none() {
                begin += 1;
                continue;
            }
            let at = voice[begin].start - bar_start;
            let mut end = begin + 1;
            if voice[begin].duration.beams > 0 {
                while end < voice.len()
                    && voice[end].index.is_some()
                    && voice[end].duration.beams > 0
                    && voice[end].duration.triplet == voice[begin].duration.triplet
                    && (voice[end].start - bar_start) / grid.pulse == at / grid.pulse
                {
                    end += 1;
                }
            }
            if end > begin + 1 {
                for i in begin..end {
                    for level in 0..usize::from(voice[i].duration.beams) {
                        let prev = i > begin && usize::from(voice[i - 1].duration.beams) > level;
                        let next = i + 1 < end && usize::from(voice[i + 1].duration.beams) > level;
                        voice[i].beams[level] = Some(match (prev, next) {
                            (true, true) => "continue",
                            (true, false) => "end",
                            (false, true) => "begin",
                            (false, false) if i == begin => "forward hook",
                            (false, false) => "backward hook",
                        });
                    }
                }
            }
            let (low, high) = pitch_range(&voice[begin..end], slots).unwrap();
            groups.push((
                v,
                begin,
                end,
                voice[begin].start,
                voice[end - 1].end(),
                i32::from(low) + i32::from(high),
            ));
            begin = end;
        }
    }
    for &(v, begin, end, start, stop, center) in &groups {
        let mut other_min = i32::MAX;
        let mut other_max = i32::MIN;
        if voices.len() > 1 {
            for &(other, _, _, a, b, pitch) in &groups {
                if other != v && a < stop && start < b {
                    other_min = other_min.min(pitch);
                    other_max = other_max.max(pitch);
                }
            }
        }
        let up = if other_min != i32::MAX {
            center * 2 >= other_min + other_max
        } else {
            center < if hand == 0 { 142 } else { 100 }
        };
        for p in &mut voices[v][begin..end] {
            p.up = up;
        }
    }
    for voice in voices {
        let mut i = 0;
        while i < voice.len() {
            if !voice[i].duration.triplet {
                i += 1;
                continue;
            }
            let start = i;
            let first = &voice[start];
            let pulse = (first.duration.units * 3).min(DIV);
            let next = ((first.start - bar_start) / pulse + 1) * pulse + bar_start;
            i += 1;
            while i < voice.len() && voice[i].duration.triplet && voice[i].start < next {
                i += 1;
            }
            let beamed = i - start > 1
                && voice[start..i]
                    .iter()
                    .all(|p| p.index.is_some() && p.beams[0].is_some());
            voice[start].tuplet_start = true;
            voice[start].tuplet_beamed = beamed;
            voice[i - 1].tuplet_end = true;
            voice[i - 1].tuplet_beamed = beamed;
        }
    }
}

fn arrange(spans: &mut [Span], slots: &[Slot], grid: Grid, bar_end: i32) -> Vec<Vec<Piece>> {
    let bar_start = grid.start;
    spans.sort_by_key(|s| (s.start, s.end, s.index));
    let mut allocated: Vec<Vec<Span>> = Vec::new();
    for &span in spans.iter() {
        if let Some(v) = allocated
            .iter_mut()
            .find(|v| v.last().is_none_or(|p| p.end <= span.start))
        {
            v.push(span);
        } else {
            allocated.push(vec![span]);
        }
    }
    if allocated.is_empty() {
        let mut voice = Vec::new();
        rest(bar_start, bar_end, true, false, grid, &mut voice);
        return vec![voice];
    }
    allocated
        .iter()
        .enumerate()
        .map(|(v, parts)| {
            let mut out = Vec::new();
            let mut pos = bar_start;
            for span in parts {
                let covered = v != 0
                    || allocated.len() > 1
                        && spans.iter().any(|s| s.start <= pos && s.end >= span.start);
                rest(pos, span.start, false, covered, grid, &mut out);
                let slot = &slots[span.index];
                decompose(span.start, span.end, grid, false, |start, duration| {
                    let mut p = piece(start, duration, Some(span.index));
                    p.tied_in = start > slot.start;
                    p.tied_out = p.end() < slot.end;
                    out.push(p);
                });
                pos = span.end;
            }
            let covered = v != 0
                || allocated.len() > 1 && spans.iter().any(|s| s.start <= pos && s.end >= bar_end);
            rest(pos, bar_end, false, covered, grid, &mut out);
            out
        })
        .collect()
}

pub(super) fn bars(
    staves: &[Vec<Slot>; 2],
    marks: &BTreeMap<i32, Change>,
    end: i32,
) -> Result<Vec<Bar>, String> {
    let types = lengths();
    let mut bars = Vec::new();
    let mut start = 0;
    let mut meter = (4, 4);
    let mut meters = marks
        .iter()
        .filter_map(|(&t, m)| m.meter.map(|v| (t, v)))
        .peekable();
    while start < end {
        while meters.peek().is_some_and(|(t, _)| *t <= start) {
            meter = meters.next().unwrap().1;
        }
        let nominal = start + DIV * 4 * i32::from(meter.0) / i32::from(meter.1);
        let stop = meters.peek().map_or(nominal, |(t, _)| (*t).min(nominal));
        if bars.len() >= MAX_MEASURES {
            return Err("This score has too many measures. Choose a shorter MIDI.".into());
        }
        bars.push(Bar {
            start,
            end: stop,
            meter,
            hands: [Vec::new(), Vec::new()],
        });
        start = stop;
    }
    for (hand, slots) in staves.iter().enumerate() {
        let mut spans = vec![Vec::new(); bars.len()];
        for (i, s) in slots.iter().enumerate() {
            let mut bar = bars.partition_point(|b| b.end <= s.start);
            while bar < bars.len() && bars[bar].start < s.end {
                spans[bar].push(Span {
                    index: i,
                    start: s.start.max(bars[bar].start),
                    end: s.end.min(bars[bar].end),
                });
                bar += 1;
            }
        }
        for (spans, b) in spans.iter_mut().zip(&mut bars) {
            let compound = b.meter.0 >= 6 && b.meter.0.is_multiple_of(3) && b.meter.1 >= 8;
            let pulse = DIV * if compound { 12 } else { 4 } / i32::from(b.meter.1);
            let grid = Grid {
                types: &types,
                start: b.start,
                pulse,
            };
            let mut voices = arrange(spans, slots, grid, b.end);
            notation_marks(&mut voices, slots, grid, hand);
            b.hands[hand] = voices;
        }
    }
    Ok(bars)
}

#[test]
fn mixed_chord_splits_at_the_beat_and_retains_ties() {
    let units = DIV / 24;
    let slot = Slot {
        start: 46 * units,
        end: 63 * units,
        pitches: vec![60, 72],
        short: false,
    };
    let sections = bars(&[vec![slot], vec![]], &BTreeMap::new(), 63 * units).unwrap();
    let notes: Vec<_> = sections[0].hands[0][0]
        .iter()
        .filter(|p| p.index.is_some())
        .collect();
    assert_eq!(
        notes.iter().map(|p| p.start / units).collect::<Vec<_>>(),
        [46, 48, 60]
    );
    assert_eq!(
        notes
            .iter()
            .map(|p| p.duration.units / units)
            .collect::<Vec<_>>(),
        [2, 12, 3]
    );
    assert_eq!(
        notes
            .iter()
            .map(|p| (p.tied_in, p.tied_out))
            .collect::<Vec<_>>(),
        [(false, true), (true, true), (true, false)]
    );
}
