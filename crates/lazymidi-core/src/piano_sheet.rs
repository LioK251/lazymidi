//! Convert a performance into a two-staff score. Playback always follows the source MIDI.
use crate::smf::{EventKind, Smf};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

mod layout;
mod rhythm;
#[cfg(test)]
mod tests;
mod xml;

pub struct PianoSheet {
    pub metadata: Value,
    pub playback: Vec<u8>,
}

// Divisible by the straight, triplet and 1/64 meter grids used by both detail modes.
const DIV: i32 = 192;
const MAX_NOTES: usize = 20_000;
const MAX_BEATS: f64 = 8_000.0;
const MAX_MEASURES: usize = 2_000;

#[derive(Clone, Default)]
struct Change {
    key: Option<(i8, bool)>,
    meter: Option<(u8, u8)>,
    tempo: Option<f64>,
}

#[derive(Clone)]
struct Played {
    track: usize,
    pitch: u8,
    start: f64,
    end: f64,
    hand: usize,
}

struct Track {
    id: String,
    name: String,
    piano: bool,
    source: (usize, u8),
}

fn text_name(bytes: &[u8]) -> String {
    let decoded = std::str::from_utf8(bytes)
        .map(str::to_owned)
        .unwrap_or_else(|_| bytes.iter().copied().map(char::from).collect());
    decoded
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}

fn score_title(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let lower = stem.to_ascii_lowercase();
    if let Some(offset) = lower.rfind("_transkun") {
        let suffix = offset + "_transkun".len();
        let tail = &lower[suffix..];
        let rest = tail
            .strip_suffix("_sheets")
            .or_else(|| tail.strip_suffix("_hands"))
            .unwrap_or(tail);
        if rest.is_empty()
            || rest
                .strip_prefix('_')
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|n| n.is_ascii_digit()))
        {
            return format!("{}{}", &stem[..offset], &stem[suffix..])
                .trim()
                .to_owned();
        }
    }
    stem.trim().to_owned()
}

type Parsed = (Vec<Track>, Vec<Played>, BTreeMap<u64, Change>);

fn notes_and_marks(smf: &Smf) -> Result<Parsed, String> {
    let mut tracks = Vec::new();
    let mut notes = Vec::new();
    let mut changes = BTreeMap::<u64, Change>::new();
    let ppq = f64::from(smf.division);
    for (track_no, events) in smf.tracks.iter().enumerate() {
        let name = events
            .iter()
            .find_map(|event| match &event.kind {
                EventKind::Meta { kind: 3, data } => Some(text_name(data)),
                _ => None,
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Track {}", track_no + 1));
        let mut programs = [0u8; 16];
        let mut ids = [None; 16];
        let mut held = BTreeMap::<(u8, u8), VecDeque<u64>>::new();
        for event in events {
            match &event.kind {
                EventKind::Meta { kind, data } => match (*kind, data.as_slice()) {
                    (0x51, &[a, b, c]) => {
                        let micros = u32::from_be_bytes([0, a, b, c]);
                        if micros == 0 {
                            return Err("Invalid MIDI tempo.".into());
                        }
                        changes.entry(event.tick).or_default().tempo =
                            Some(60_000_000.0 / f64::from(micros));
                    }
                    (0x58, &[n, power, ..]) => {
                        if !(1..=32).contains(&n) || power > 6 {
                            return Err("Unsupported time signature.".into());
                        }
                        changes.entry(event.tick).or_default().meter = Some((n, 1 << power));
                    }
                    (0x59, &[fifths, mode]) => {
                        let fifths = fifths as i8;
                        if !(-7..=7).contains(&fifths) || mode > 1 {
                            return Err("Invalid MIDI key signature.".into());
                        }
                        changes.entry(event.tick).or_default().key = Some((fifths, mode == 1));
                    }
                    _ => {}
                },
                EventKind::Channel { status, data } if status & 15 != 9 => {
                    let channel = status & 15;
                    let slot = usize::from(channel);
                    match (status >> 4, data.as_slice()) {
                        (12, &[program]) => programs[slot] = program,
                        (9, &[pitch, velocity]) if velocity != 0 => {
                            if ids[slot].is_none() {
                                ids[slot] = Some(tracks.len());
                                tracks.push(Track {
                                    id: format!("{track_no}:{channel}"),
                                    name: name.clone(),
                                    piano: programs[slot] < 8,
                                    source: (track_no, channel),
                                });
                            }
                            held.entry((channel, pitch))
                                .or_default()
                                .push_back(event.tick);
                        }
                        (8 | 9, &[pitch, _]) => {
                            if let Some(start) = held
                                .get_mut(&(channel, pitch))
                                .and_then(VecDeque::pop_front)
                            {
                                if event.tick > start {
                                    notes.push(Played {
                                        track: ids[slot].unwrap(),
                                        pitch,
                                        start: start as f64 / ppq,
                                        end: event.tick as f64 / ppq,
                                        hand: 0,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if held.values().any(|queue| !queue.is_empty()) {
            return Err(
                "MIDI contains notes without releases. Repair or re-export the MIDI first.".into(),
            );
        }
    }
    if notes.is_empty() {
        return Err("This MIDI has no pitched notes to display.".into());
    }
    Ok((tracks, notes, changes))
}

fn selected_tracks(tracks: &[Track], requested: Option<&[String]>) -> Result<Vec<usize>, String> {
    if let Some(ids) = requested {
        if ids.is_empty() {
            return Err("Select at least one available track.".into());
        }
        let mut seen = BTreeSet::new();
        let indices: BTreeMap<&str, usize> = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id.as_str(), i))
            .collect();
        return ids
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .map(|id| {
                indices
                    .get(id.as_str())
                    .copied()
                    .ok_or_else(|| "Select at least one available track.".to_owned())
            })
            .collect();
    }
    let piano = tracks.iter().any(|track| track.piano);
    Ok(tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| !piano || track.piano)
        .map(|(i, _)| i)
        .collect())
}

pub fn generate(
    bytes: &[u8],
    filename: &str,
    track_ids: Option<&[String]>,
    split: u8,
    rhythm: &str,
) -> Result<PianoSheet, String> {
    if !(21..=108).contains(&split) {
        return Err("Staff split must be a piano note from 21 to 108.".into());
    }
    if !matches!(rhythm, "clean" | "normal" | "fine") {
        return Err("Choose clean, normal or fine rhythm detail.".into());
    }
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Piano notation supports MIDI files up to 8 MiB.".into());
    }
    let smf = Smf::parse(bytes).map_err(|_| "This file could not be read as MIDI.".to_owned())?;
    if smf.format > 1 || smf.division <= 0 {
        return Err("Piano notation requires a beat-based type 0 or type 1 MIDI file.".into());
    }
    let (tracks, mut notes, changes) = notes_and_marks(&smf)?;
    let indices = selected_tracks(&tracks, track_ids)?;
    let selection: BTreeSet<_> = indices.iter().copied().collect();
    notes.retain(|note| selection.contains(&note.track));
    if notes.is_empty() {
        return Err("The selected tracks have no playable notes.".into());
    }
    let source_end = notes.iter().map(|note| note.end).fold(0.0, f64::max);
    if notes.len() > MAX_NOTES || source_end > MAX_BEATS {
        return Err("This score is too large. Select fewer tracks or a shorter MIDI (up to 20,000 notes / 8,000 beats).".into());
    }
    let can_split_chords = rhythm::assign_hands(&mut notes, &tracks, &indices, split);
    let detail = match rhythm {
        "clean" => 2,
        "fine" => 8,
        _ => 4,
    };
    let mut performance = rhythm::fit_performance(&mut notes, &changes, detail);
    let mut marks = BTreeMap::<i32, Change>::new();
    for (tick, change) in changes {
        let beat = tick as f64 / f64::from(smf.division);
        if beat <= source_end {
            let dest = marks
                .entry((beat * f64::from(DIV)).round_ties_even() as i32)
                .or_default();
            dest.meter = change.meter.or(dest.meter);
            dest.tempo = change.tempo.or(dest.tempo);
            dest.key = change.key.or(dest.key);
        }
    }
    let staves = rhythm::quantize(&mut notes, detail, can_split_chords, performance.is_some());
    if marks.values().all(|m| m.key.is_none()) && notes.len() >= 12 {
        if let Some(key) = rhythm::estimate_key(&staves) {
            marks.entry(0).or_default().key = Some(key);
        }
    }
    let end = staves
        .iter()
        .flat_map(|v| v.iter())
        .map(|v| v.end)
        .max()
        .unwrap_or(DIV);
    if let Some((bpm, timing)) = &mut performance {
        for mark in marks.values_mut() {
            mark.tempo = None;
        }
        marks.entry(0).or_default().tempo = Some(*bpm);
        let beat = f64::from(end) / f64::from(DIV);
        if timing.last().is_some_and(|p| p.0 < beat) {
            timing.push((beat, source_end * 0.5));
        }
    }
    let musicxml = xml::score(&score_title(filename), &staves, &marks, end)?;
    let mut metadata = json!({
        "musicxml": musicxml, "split": split, "rhythm": rhythm,
        "tracks": tracks.iter().map(|t|json!({"id":t.id,"name":t.name,"piano":t.piano})).collect::<Vec<_>>(),
        "track_ids": indices.iter().map(|&i|&tracks[i].id).collect::<Vec<_>>()
    });
    if let Some((bpm, timing)) = performance {
        metadata["estimated_tempo"] = json!((bpm * 10.0).round_ties_even() / 10.0);
        metadata["timing"] = json!(timing
            .into_iter()
            .map(|(beat, time)| json!({"beat":beat,"time":time}))
            .collect::<Vec<_>>());
    }
    let channels: BTreeSet<_> = indices.iter().map(|&i| tracks[i].source).collect();
    let has_excluded = smf.tracks.iter().enumerate().any(|(t, events)| {
        events.iter().any(|e|
        matches!(&e.kind, EventKind::Channel {status,..} if !channels.contains(&(t,status & 15)))
    )
    });
    let playback = if has_excluded {
        smf.filtered(|t, c| channels.contains(&(t, c))).write()?
    } else {
        bytes.to_vec()
    };
    Ok(PianoSheet { metadata, playback })
}
