use super::{notes_and_marks, Change, EventKind, Played, Smf, Track};
use crate::smf::Event;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Hand {
    Right,
    Left,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct HandSettings {
    pub split: u8,
    pub overrides: BTreeMap<String, Hand>,
    pub revision: u64,
}

impl Default for HandSettings {
    fn default() -> Self {
        Self {
            split: 60,
            overrides: BTreeMap::new(),
            revision: 0,
        }
    }
}

fn named(name: &str) -> Option<usize> {
    let normalized = name
        .to_lowercase()
        .replace("l.h", "lh")
        .replace("r.h", "rh");
    let mut words = normalized.split(|c: char| !c.is_alphanumeric());
    let left = words
        .clone()
        .any(|w| matches!(w, "left" | "lefthand" | "lh"));
    let right = words.any(|w| matches!(w, "right" | "righthand" | "rh"));
    (left != right).then_some(usize::from(left))
}

#[derive(Clone)]
struct Position {
    center: f64,
    last: f64,
    held: Vec<(u8, f64)>,
}

impl Position {
    fn new(center: f64) -> Self {
        Self {
            center,
            last: -10.,
            held: Vec::new(),
        }
    }

    fn move_to(
        &mut self,
        pitches: &[&Played],
        at: f64,
        seconds: f64,
        side: usize,
        split: f64,
    ) -> f64 {
        self.held.retain(|&(_, end)| end > at + 0.06);
        if pitches.is_empty() {
            return 0.;
        }
        let mut sum = 0.;
        let mut cost = 0.;
        for note in pitches {
            let pitch = f64::from(note.pitch);
            sum += pitch;
            let distance = if side == 0 {
                split - pitch
            } else {
                pitch - split
            };
            cost += (distance - 2.).max(0.) * 0.45 + (distance - 10.).max(0.) * 1.1;
            self.held.retain(|&(p, _)| p != note.pitch);
            self.held.push((note.pitch, note.end));
        }
        let (low, high) = self
            .held
            .iter()
            .fold((127, 0), |(lo, hi), &(p, _)| (lo.min(p), hi.max(p)));
        cost += (f64::from(high - low) - 12.).max(0.).powi(2) * 1.8
            + self.held.len().saturating_sub(5) as f64 * 8.;
        // Limit state even for piano rolls with impossible spans or long untrimmed releases.
        self.held.drain(..self.held.len().saturating_sub(5));
        let next = sum / pitches.len() as f64;
        let dt = seconds - self.last;
        let step = (next - self.center).abs();
        cost += step * (0.1 + 0.5 * (-dt / 1.6).exp());
        if dt <= 0.28 && step <= 7. {
            cost -= 3.5;
        }
        self.center = next;
        self.last = seconds;
        cost
    }
}

#[derive(Clone)]
struct State {
    hands: [Position; 2],
    cost: f64,
    parent: usize,
    mask: u16,
}

fn note_id(note: &Played, tracks: &[Track]) -> String {
    format!("{}:{}", tracks[note.track].source.0, note.on)
}

pub(super) fn assign(
    notes: &mut [Played],
    tracks: &[Track],
    changes: &BTreeMap<u64, Change>,
    division: i16,
    settings: &HandSettings,
) -> Result<(), String> {
    let split = settings.split;
    if !(21..=108).contains(&split) {
        return Err("Invalid piano split.".into());
    }
    let mut labels: Vec<_> = tracks.iter().map(|t| named(&t.name)).collect();
    let piano: Vec<_> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.piano)
        .map(|(i, _)| i)
        .collect();
    if split == 60 && piano.len() == 2 && piano.iter().all(|&i| labels[i].is_none()) {
        let center = |id| {
            let mut p: Vec<_> = notes
                .iter()
                .filter(|n| n.track == id && n.piano)
                .map(|n| n.pitch)
                .collect();
            p.sort_unstable();
            let mid = p.len() / 2;
            p.get(mid)
                .map(|&v| (f64::from(v) + f64::from(p[(p.len() - 1) / 2])) / 2.)
        };
        if let (Some(a), Some(b)) = (center(piano[0]), center(piano[1])) {
            if (a - b).abs() >= 12. {
                labels[piano[0]] = Some(usize::from(a < b));
                labels[piano[1]] = Some(usize::from(b < a));
            }
        }
    }
    let mut order = Vec::new();
    for (i, note) in notes.iter_mut().enumerate() {
        note.hand = labels[note.track].unwrap_or(usize::from(note.pitch < split));
        if note.piano {
            order.push(i);
        }
    }
    if order.len() > 250_000 {
        return Err(
            "Choose a shorter MIDI for hand analysis (250,000 piano notes maximum).".into(),
        );
    }
    order.sort_by(|&a, &b| notes[a].start.total_cmp(&notes[b].start).then(a.cmp(&b)));
    let anchor = f64::from(split);
    let mut beam = vec![State {
        hands: [Position::new(anchor + 7.), Position::new(anchor - 12.)],
        cost: 0.,
        parent: 0,
        mask: 0,
    }];
    let mut path = Vec::new();
    let mut tempos = changes
        .iter()
        .filter_map(|(&tick, m)| m.tempo.map(|bpm| (tick as f64 / f64::from(division), bpm)))
        .peekable();
    let (mut prev, mut seconds, mut bpm) = (0., 0., 120.);
    let mut start = 0;
    while start < order.len() {
        let at = notes[order[start]].start;
        while let Some(&(beat, tempo)) = tempos.peek().filter(|&&(beat, _)| beat <= at) {
            seconds += (beat - prev) * 60. / bpm;
            prev = beat;
            bpm = tempo;
            tempos.next();
        }
        seconds += (at - prev) * 60. / bpm;
        prev = at;
        let window = (0.045 * bpm / 60.).clamp(0.035, 0.105);
        let mut end = start + 1;
        while end < order.len() && notes[order[end]].start - at <= window {
            end += 1;
        }
        let group = &mut order[start..end];
        group.sort_by_key(|&i| notes[i].pitch);
        // Dense clusters beyond a playable chord keep their track or register assignment.
        if group.len() <= 12
            && split == 60
            && group.iter().any(|&i| labels[notes[i].track].is_none())
        {
            let mut candidates = Vec::new();
            for cut in 0..=group.len() {
                if cut > 0 && labels[notes[group[cut - 1]].track].is_some() {
                    continue;
                }
                let mut parts = [Vec::new(), Vec::new()];
                let mut mask = 0;
                for (pos, &index) in group.iter().enumerate() {
                    let n = &notes[index];
                    let side = labels[n.track].unwrap_or(usize::from(pos < cut));
                    mask |= (side as u16) << pos;
                    parts[side].push(n);
                }
                for (parent, old) in beam.iter().enumerate() {
                    let mut next = old.clone();
                    next.parent = parent;
                    next.mask = mask;
                    for (side, pitches) in parts.iter().enumerate() {
                        next.cost += next.hands[side].move_to(pitches, at, seconds, side, anchor);
                    }
                    let [r, l] = &next.hands;
                    if seconds - l.last < 0.6 && seconds - r.last < 0.6 {
                        next.cost += (l.center - r.center - 2.).max(0.) * 0.5;
                    }
                    candidates.push(next);
                }
            }
            candidates.sort_by(|a, b| a.cost.total_cmp(&b.cost));
            candidates.truncate(8);
            path.push((
                start..end,
                candidates
                    .iter()
                    .map(|s| (s.parent, s.mask))
                    .collect::<Vec<_>>(),
            ));
            beam = candidates;
        }
        start = end;
    }
    let mut best = 0;
    for (range, choices) in path.into_iter().rev() {
        let (parent, mask) = choices[best];
        for (pos, &i) in order[range].iter().enumerate() {
            notes[i].hand = usize::from((mask >> pos) & 1);
        }
        best = parent;
    }
    if !settings.overrides.is_empty() {
        for n in notes.iter_mut().filter(|n| n.piano) {
            if let Some(&hand) = settings.overrides.get(&note_id(n, tracks)) {
                n.hand = hand as usize;
            }
        }
    }
    Ok(())
}

// Match Tone's normalized tracks by events. Its track indices change after filtering.
type Assignment = (String, u8, u8, u64, u64, Hand);
pub(super) fn assignments(notes: &[Played], tracks: &[Track], smf: &Smf) -> Vec<Assignment> {
    notes
        .iter()
        .filter(|n| n.piano)
        .map(|n| {
            let (track, channel) = tracks[n.track].source;
            let events = &smf.tracks[track];
            (
                note_id(n, tracks),
                channel,
                n.pitch,
                events[n.on].tick,
                events[n.off].tick,
                if n.hand == 0 { Hand::Right } else { Hand::Left },
            )
        })
        .collect()
}

fn prepared(
    bytes: &[u8],
    settings: &HandSettings,
) -> Result<(Smf, Vec<Track>, Vec<Played>), String> {
    let smf = Smf::parse(bytes)?;
    if smf.division <= 0 || smf.format > 1 {
        return Err("Hand detection requires beat-based type 0 or 1 MIDI.".into());
    }
    let (tracks, mut notes, changes) = notes_and_marks(&smf)?;
    assign(&mut notes, &tracks, &changes, smf.division, settings)?;
    Ok((smf, tracks, notes))
}

pub fn analyze(bytes: &[u8], settings: &HandSettings) -> Result<serde_json::Value, String> {
    let (smf, tracks, notes) = prepared(bytes, settings)?;
    Ok(serde_json::json!(assignments(&notes, &tracks, &smf)))
}

pub fn split_midi(bytes: &[u8], settings: &HandSettings) -> Result<Vec<u8>, String> {
    let (mut smf, tracks, notes) = prepared(bytes, settings)?;
    if !notes.iter().any(|n| n.piano) {
        return Err("This MIDI has no piano notes to split.".into());
    }
    let mut sides: Vec<_> = smf.tracks.iter().map(|t| vec![None; t.len()]).collect();
    let mut controllers = vec![[None; 16]; smf.tracks.len()];
    for n in notes.iter().filter(|n| n.piano) {
        let (track, channel) = tracks[n.track].source;
        let t = &mut sides[track];
        t[n.on] = Some(n.hand as u8);
        t[n.off] = Some(n.hand as u8);
        // Tone discards the first track if it has no notes. Give channel controls to one playing hand.
        controllers[track][usize::from(channel)].get_or_insert(n.hand as u8);
    }
    let mut output = Vec::new();
    for ((events, side), channels) in smf.tracks.into_iter().zip(sides).zip(controllers) {
        let mut parts = [Vec::new(), Vec::new()];
        let mut other = Vec::new();
        for (e, h) in events.into_iter().zip(side) {
            let hand = match e.kind {
                EventKind::Channel { status, .. } if status >= 0xb0 => {
                    channels[usize::from(status & 15)]
                }
                _ => h,
            };
            if let Some(h) = hand {
                parts[usize::from(h)].push(e);
            } else {
                other.push(e);
            }
        }
        // Keep shared channel controllers and metadata exactly once at their source ticks.
        output.push(other);
        for (mut part, name) in parts.into_iter().zip(["Right Hand", "Left Hand"]) {
            if part.is_empty() {
                continue;
            }
            part.insert(
                0,
                Event {
                    tick: 0,
                    kind: EventKind::Meta {
                        kind: 3,
                        data: name.as_bytes().to_vec(),
                    },
                },
            );
            part.push(Event {
                tick: part.last().unwrap().tick,
                kind: EventKind::Meta {
                    kind: 0x2f,
                    data: vec![],
                },
            });
            output.push(part);
        }
    }
    smf.format = 1;
    smf.tracks = output;
    smf.write()
}
