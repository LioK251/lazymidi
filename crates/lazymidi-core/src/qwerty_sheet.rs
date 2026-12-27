//! Generate Virtual Piano text and the starting chord index for each rendered line.

use crate::smf::{EventKind, Smf};
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

mod imported;
pub use imported::{imported_spans, transpose_imported, transpose_sequence};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ChordSpan {
    pub chord: usize,
    // Match the viewer's JavaScript string offsets.
    pub start: usize,
    pub end: usize,
}

type ChordLines = Vec<Vec<ChordSpan>>;

pub struct Sheet {
    pub text: String,
    pub line_chord_map: Vec<usize>,
    pub line_chord_spans: ChordLines,
}

const SCALE: &[u8] =
    b"1234567890qwert1!2@34$5%6^78*9(0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnmyuiopasdfghj";
const SHIFTED: &[u8] = b"!@#$%^&*()QWERTYUIOPASDFGHJKLZXCBVNM";

#[derive(Deserialize)]
#[serde(default)]
struct Options {
    resilience: f64,
    quantize: f64,
    sequential_quantizes: bool,
    classic_chord_order: bool,
    break_lines_every: f64,
    break_lines_how: String,
    transpose_mode: Option<String>,
    auto_transpose: bool,
    multi_transpose: bool,
    manual_transpose_points: Vec<Point>,
    place_shifted_notes: String,
    place_out_of_range_notes: String,
    curly_braces_for_quantized_chords: bool,
    include_out_of_range: bool,
    show_tempo_timing_marks: bool,
    show_out_of_range_text_marks: bool,
    out_of_range_separator: String,
    show_bpm_changes_as_comments: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            resilience: 2.0,
            quantize: 35.0,
            sequential_quantizes: false,
            classic_chord_order: true,
            break_lines_every: 4.0,
            break_lines_how: "manually".into(),
            transpose_mode: None,
            auto_transpose: true,
            multi_transpose: false,
            manual_transpose_points: Vec::new(),
            place_shifted_notes: "start".into(),
            place_out_of_range_notes: "inorder".into(),
            curly_braces_for_quantized_chords: false,
            include_out_of_range: true,
            show_tempo_timing_marks: true,
            show_out_of_range_text_marks: true,
            out_of_range_separator: ":".into(),
            show_bpm_changes_as_comments: true,
        }
    }
}

#[derive(Deserialize)]
struct Point {
    chord: usize,
    value: i32,
}

struct Tempo {
    tick: u64,
    seconds: f64,
    seconds_per_tick: f64,
    bpm: f64,
}

impl Tempo {
    fn at(&self, tick: u64) -> f64 {
        self.seconds + self.seconds_per_tick * (tick - self.tick) as f64
    }
}

fn tempos(midi: &Smf) -> Result<Vec<Tempo>> {
    if midi.division <= 0 {
        return Err("QWERTY sheets require beat-based MIDI timing.".into());
    }
    let resolution = f64::from(midi.division);
    let initial_scale = 60.0 / (120.0 * resolution);
    let mut result = vec![Tempo {
        tick: 0,
        seconds: 0.0,
        seconds_per_tick: initial_scale,
        bpm: 60.0 / (initial_scale * resolution),
    }];
    // PrettyMIDI takes its tempo map from the first track, including for type 1 files.
    for event in midi.tracks.first().ok_or("MIDI contains no tracks.")? {
        if let EventKind::Meta { kind: 0x51, data } = &event.kind {
            let [a, b, c, ..] = data.as_slice() else {
                return Err("Invalid MIDI tempo.".into());
            };
            let us = u32::from_be_bytes([0, *a, *b, *c]);
            if us == 0 {
                return Err("Invalid MIDI tempo.".into());
            }
            let scale = 60.0 / ((60_000_000.0 / f64::from(us)) * resolution);
            let previous = result.last().unwrap();
            if previous.seconds_per_tick == scale {
                continue;
            }
            let tempo = Tempo {
                tick: event.tick,
                seconds: previous.at(event.tick),
                seconds_per_tick: scale,
                bpm: 60.0 / (scale * resolution),
            };
            if event.tick == 0 {
                result[0] = tempo;
            } else {
                result.push(tempo);
            }
        }
    }
    Ok(result)
}

struct Chord {
    start: f64,
    bpm: f64,
    pitches: Vec<u8>,
    quantized: bool,
}

impl Chord {
    fn seconds_per_beat(&self) -> f64 {
        1.0 / (self.bpm / 60.0)
    }
}

fn chords(midi: &Smf, opt: &Options) -> Result<Vec<Chord>> {
    let tempos = tempos(midi)?;
    let mut notes = Vec::new();
    let mut order = 0usize;
    for track in &midi.tracks {
        let mut held: HashMap<(u8, u8), Vec<(u64, usize)>> = HashMap::new();
        for event in track {
            let EventKind::Channel { status, data } = &event.kind else {
                continue;
            };
            let channel = status & 0x0f;
            let command = status >> 4;
            if channel == 9 || !matches!(command, 8 | 9) {
                continue;
            }
            let &[pitch, velocity] = data.as_slice() else {
                return Err("Invalid MIDI note.".into());
            };
            if pitch > 127 || velocity > 127 {
                return Err("Invalid MIDI note data.".into());
            }
            if command == 9 && velocity != 0 {
                held.entry((channel, pitch))
                    .or_default()
                    .push((event.tick, order));
                order += 1;
            } else if let Some(starts) = held.get_mut(&(channel, pitch)) {
                // PrettyMIDI releases all earlier overlapping strikes of this pitch together.
                let count = starts.partition_point(|&(tick, _)| tick < event.tick);
                notes.extend(
                    starts[..count]
                        .iter()
                        .map(|&(tick, order)| (tick, pitch, order)),
                );
                if count == 0 || count == starts.len() {
                    held.remove(&(channel, pitch));
                } else {
                    starts.drain(..count);
                }
            }
        }
    }
    if opt.classic_chord_order {
        notes.sort_unstable();
    } else {
        notes.sort_unstable_by_key(|&(tick, _, order)| (tick, order));
    }
    let mut groups: Vec<Chord> = Vec::new();
    let mut previous_start = 0.0;
    for (tick, pitch, _) in notes {
        let tempo = &tempos[tempos.partition_point(|t| t.tick <= tick) - 1];
        let start = tempo.at(tick);
        let previous = std::mem::replace(&mut previous_start, start);
        if let Some(chord) = groups.last_mut() {
            let anchor = if opt.sequential_quantizes {
                previous
            } else {
                chord.start
            };
            if start - anchor < opt.quantize / 1000.0 {
                chord.quantized |= start - chord.start > 0.001;
                chord.pitches.push(pitch);
                continue;
            }
        }
        groups.push(Chord {
            start,
            bpm: tempo.bpm,
            pitches: vec![pitch],
            quantized: false,
        });
    }
    Ok(groups)
}

fn key(pitch: i32) -> Option<u8> {
    SCALE.get(usize::try_from(pitch - 21).ok()?).copied()
}

fn best_shift(chords: &[Chord], previous: i32, resilience: f64) -> i32 {
    let mut counts = [0i64; 128];
    for &pitch in chords.iter().flat_map(|c| &c.pitches) {
        counts[usize::from(pitch)] += 1;
    }
    let score = |shift: i32| -> i64 {
        counts
            .iter()
            .enumerate()
            .map(|(pitch, count)| {
                let n = pitch as i32 + shift;
                let weight = match key(n) {
                    Some(_) if !(36..=96).contains(&n) => 2,
                    Some(c) if SHIFTED.contains(&c) => 1,
                    Some(_) => 3,
                    None => 0,
                };
                count * weight
            })
            .sum()
    };
    let mut best = previous;
    let mut best_score = score(previous);
    for shift in -12..=12 {
        let value = score(shift);
        if (value - best_score) as f64 > resilience {
            best = shift;
            best_score = value;
        }
    }
    best
}

fn shift(chords: &mut [Chord], amount: i32) {
    for pitch in chords.iter_mut().flat_map(|c| &mut c.pitches) {
        *pitch = (i32::from(*pitch) + amount).clamp(21, 108) as u8;
    }
}

fn transpose(chords: &mut [Chord], opt: &Options, mode: &str) -> (i32, BTreeMap<usize, i32>) {
    let mut regions = BTreeMap::new();
    match mode {
        "auto" => {
            let amount = best_shift(chords, 0, opt.resilience);
            shift(chords, amount);
            return (amount, regions);
        }
        "multi" => {
            let mut boundary = 0;
            let mut beats = 0.0;
            let mut previous = 0;
            for i in 0..chords.len() {
                if let Some(next) = chords.get(i + 1) {
                    beats += (next.start - chords[i].start) / chords[i].seconds_per_beat();
                    if beats < opt.break_lines_every {
                        continue;
                    }
                }
                let region = &mut chords[boundary..=i];
                previous = best_shift(region, previous, opt.resilience);
                shift(region, previous);
                regions.insert(boundary, previous);
                boundary = i + 1;
                beats = 0.0;
            }
        }
        "manual" => {
            regions.insert(0, 0);
            for point in &opt.manual_transpose_points {
                regions.insert(point.chord, point.value);
            }
            let mut end = chords.len();
            for (&start, &value) in regions.iter().rev() {
                if start < end {
                    shift(&mut chords[start..end], value);
                    end = start;
                }
            }
        }
        _ => {}
    }
    (0, regions)
}

fn render_chord(chord: &mut Chord, opt: &Options) -> String {
    if opt.classic_chord_order {
        chord.pitches.sort_unstable();
        chord.pitches.dedup();
    } else {
        let mut seen = [false; 128];
        chord
            .pitches
            .retain(|&p| !std::mem::replace(&mut seen[usize::from(p)], true));
    }
    let curly = chord.quantized && opt.curly_braces_for_quantized_chords;
    let brackets = (chord.pitches.len() > 1).then_some(if curly { ('{', '}') } else { ('[', ']') });
    render_keys(&chord.pitches, brackets, opt)
}

fn render_keys(pitches: &[u8], brackets: Option<(char, char)>, opt: &Options) -> String {
    let (mut low, mut high, mut regular, mut shifted) =
        (String::new(), String::new(), String::new(), String::new());
    for &p in pitches {
        let Some(c) = key(i32::from(p)) else {
            continue;
        };
        let target = if !(36..=96).contains(&p) {
            match opt.place_out_of_range_notes.as_str() {
                "start" => &mut low,
                "end" => &mut high,
                _ if p <= 35 => &mut low,
                _ => &mut high,
            }
        } else if SHIFTED.contains(&c) {
            &mut shifted
        } else {
            &mut regular
        };
        target.push(char::from(c));
    }
    let normal = !regular.is_empty() || !shifted.is_empty();
    let mut result = String::new();
    if let Some((open, _)) = brackets {
        result.push(open);
    }
    if !low.is_empty() {
        if opt.show_out_of_range_text_marks {
            result.push_str(&opt.out_of_range_separator);
        }
        result.push_str(&low);
        if normal {
            result.push('\'');
        }
    }
    if opt.place_shifted_notes == "start" {
        result.push_str(&shifted);
        result.push_str(&regular);
    } else {
        result.push_str(&regular);
        result.push_str(&shifted);
    }
    if !high.is_empty() {
        if opt.show_out_of_range_text_marks && (brackets.is_none() || low.is_empty() || normal) {
            result.push_str(&opt.out_of_range_separator);
        }
        result.push_str(&high);
    }
    if let Some((_, close)) = brackets {
        result.push(close);
    }
    result
}

fn separator(seconds: f64, beat: f64) -> &'static str {
    if seconds < beat / 4.0 {
        "-"
    } else if seconds < beat / 2.0 {
        " "
    } else if seconds < beat {
        " - "
    } else if seconds < beat * 2.0 {
        ", "
    } else if seconds < beat * 3.0 {
        "... "
    } else if seconds < beat * 4.0 {
        ".... "
    } else {
        "...... "
    }
}

#[derive(Default)]
struct Row {
    text: String,
    spans: Vec<ChordSpan>,
    column: usize,
}

impl Row {
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.column += text.encode_utf16().count();
    }

    fn flush(&mut self, lines: &mut Vec<(String, usize, Vec<ChordSpan>)>) {
        let mut row = std::mem::take(self);
        if let Some(first) = row.spans.first() {
            row.text.truncate(row.text.trim_end().len());
            lines.push((row.text, first.chord, row.spans));
        }
    }
}

pub fn generate(midi: &Smf, settings: &Value) -> Result<Sheet> {
    let opt: Options = if settings.is_null() {
        Options::default()
    } else {
        serde_json::from_value(settings.clone())
            .map_err(|e| format!("Invalid sheet settings: {e}"))?
    };
    if !(0.0..=1000.0).contains(&opt.quantize)
        || !(0.0..=100.0).contains(&opt.resilience)
        || !(1.0..=1000.0).contains(&opt.break_lines_every)
        || opt.manual_transpose_points.len() > 10_000
        || opt
            .manual_transpose_points
            .iter()
            .any(|p| !(-50..=50).contains(&p.value))
    {
        return Err("Invalid sheet settings.".into());
    }
    let mode = match opt.transpose_mode.as_deref() {
        Some(mode @ ("auto" | "multi" | "manual" | "none")) => mode,
        _ if !opt.auto_transpose => "none",
        _ if opt.multi_transpose => "multi",
        _ => "auto",
    };
    let mut chords = chords(midi, &opt)?;
    let (applied, regions) = transpose(&mut chords, &opt, mode);
    if !opt.include_out_of_range {
        // Keep the source indices for manual headings and range edits.
        for chord in &mut chords {
            chord.pitches.retain(|p| (36..=96).contains(p));
        }
    }
    let mut lines = Vec::new();
    let mut line = Row::default();
    let mut beats = 0.0;
    let mut previous_tempo: Option<f64> = None;
    let line_length = if opt.break_lines_how == "manually" {
        opt.break_lines_every
    } else {
        4.0
    };
    let mut last_display = None;
    if regions.is_empty() || chords.is_empty() {
        let initial = regions.get(&0).copied().unwrap_or(applied);
        lines.push((format!("Transpose by: {}", -initial), 0, Vec::new()));
        lines.push((String::new(), 0, Vec::new()));
    }
    for i in 0..chords.len() {
        let display = regions.get(&i).map(|amount| -amount);
        let heading = display.filter(|&value| mode == "manual" || last_display != Some(value));
        if heading.is_some() {
            line.flush(&mut lines);
            beats = 0.0;
        }
        let bpm = chords[i].bpm;
        if opt.show_bpm_changes_as_comments {
            if let Some(previous) = previous_tempo {
                let change = ((bpm - previous) / previous * 100.0).abs();
                if change >= 10.0 {
                    line.flush(&mut lines);
                    let direction = if bpm > previous { "faster" } else { "slower" };
                    lines.push((
                        format!(
                            "<!-- {}% {direction} - BPM changed to {} -->",
                            change as u64, bpm as u64
                        ),
                        i,
                        Vec::new(),
                    ));
                }
            } else {
                lines.push((format!("<!-- Tempo: {} BPM -->", bpm as u64), i, Vec::new()));
            }
            previous_tempo = Some(bpm);
        }
        if let Some(value) = heading {
            let mut header = format!("Transpose by: {value}");
            if let Some(previous) = last_display {
                header.push_str(&format!(" ({:+})", value - previous));
            }
            lines.push((header, i, Vec::new()));
            last_display = Some(value);
        }
        if chords[i].pitches.is_empty() {
            continue;
        }
        let start = line.column;
        line.push(&render_chord(&mut chords[i], &opt));
        if start < line.column {
            line.spans.push(ChordSpan {
                chord: i,
                start,
                end: line.column,
            });
        }
        if let Some(next) = chords[i + 1..].iter().find(|c| !c.pitches.is_empty()) {
            let gap = next.start - chords[i].start;
            let beat = chords[i].seconds_per_beat();
            line.push(if opt.show_tempo_timing_marks {
                separator(gap, beat)
            } else {
                " "
            });
            beats += gap / beat;
            if beats >= line_length {
                line.flush(&mut lines);
                beats = 0.0;
            }
        }
    }
    line.flush(&mut lines);

    let mut output = Vec::new();
    let mut map = Vec::new();
    let mut spans = Vec::new();
    for (line, start, chords) in lines {
        output.push(line);
        map.push(start);
        spans.push(chords);
    }
    // shortcut: multiline custom separators make line offsets ambiguous, offer range selection again with a single-line separator.
    if opt.out_of_range_separator.contains('\n') {
        spans.clear();
    }
    Ok(Sheet {
        text: output.join("\n"),
        line_chord_map: map,
        line_chord_spans: spans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smf::Event;
    use serde_json::json;

    fn timed_chords() -> Smf {
        let tempos = [(0, 500_000_u32), (960, 400_000), (1920, 750_000)]
            .into_iter()
            .map(|(tick, tempo)| Event {
                tick,
                kind: EventKind::Meta {
                    kind: 0x51,
                    data: tempo.to_be_bytes()[1..].to_vec(),
                },
            })
            .collect();
        let groups = [
            (0, 21),
            (0, 61),
            (7, 64),
            (0, 100),
            (120, 65),
            (120, 66),
            (480, 102),
            (960, 68),
            (1200, 73),
            (1440, 15),
            (1920, 61),
            (1920, 64),
            (2160, 70),
            (2400, 101),
        ];
        let mut track = Vec::new();
        for (tick, pitch) in groups {
            for (end, status, velocity) in [(0, 0x90, 80), (60, 0x80, 0)] {
                track.push(Event {
                    tick: tick + end,
                    kind: EventKind::Channel {
                        status,
                        data: vec![pitch, velocity],
                    },
                });
            }
        }
        track.sort_by_key(|e| e.tick);
        Smf {
            format: 1,
            division: 480,
            tracks: vec![tempos, track],
        }
    }

    #[test]
    fn text_and_chord_indices_match_the_python_generator() {
        let midi = timed_chords();
        let cases = [
            (json!({}), "Transpose by: 11\n\n<!-- Tempo: 120 BPM -->\n[:1'9qc] [Qw] - v,\n<!-- 25% faster - BPM changed to 150 -->\ne y :1,\n<!-- 46% slower - BPM changed to 80 -->\n[9q] r - C", vec![0,0,0,0,3,3,6,6]),
            (json!({"transpose_mode":"none","curly_braces_for_quantized_chords":true}), "Transpose by: 0\n\n<!-- Tempo: 120 BPM -->\n{:1'Tu:o} [Ii] - :a,\n<!-- 25% faster - BPM changed to 150 -->\nO S ,\n<!-- 46% slower - BPM changed to 80 -->\n[Tu] P - :p", vec![0,0,0,0,3,3,6,6]),
            (json!({"transpose_mode":"multi","resilience":0,"break_lines_every":2}), "<!-- Tempo: 120 BPM -->\nTranspose by: 11\n[:1'9qc] [Qw] - v,\n<!-- 25% faster - BPM changed to 150 -->\nTranspose by: -6 (-17)\nd h :1,\n<!-- 46% slower - BPM changed to 80 -->\nTranspose by: -1 (+5)\n[yi] a - :a", vec![0,0,0,3,3,3,6,6,6]),
            (json!({"transpose_mode":"manual","manual_transpose_points":[{"chord":2,"value":4},{"chord":2,"value":-2},{"chord":7,"value":1}],"show_bpm_changes_as_comments":false,"show_tempo_timing_marks":false}), "Transpose by: 0\n[:1'Tu:o] [Ii]\nTranspose by: 2 (+2)\n:o I a :1 [ry]\nTranspose by: -1 (-3)\na :a", vec![0,0,2,2,7,7]),
            (json!({"transpose_mode":"none","show_out_of_range_text_marks":false,"place_out_of_range_notes":"end","place_shifted_notes":"end","break_lines_how":"automatically"}), "Transpose by: 0\n\n<!-- Tempo: 120 BPM -->\n[uT1o] [iI] - a,\n<!-- 25% faster - BPM changed to 150 -->\nO S ,\n<!-- 46% slower - BPM changed to 80 -->\n[uT] P - p", vec![0,0,0,0,3,3,6,6]),
            (json!({"transpose_mode":"none","show_out_of_range_text_marks":false,"quantize":0}), "Transpose by: 0\n\n<!-- Tempo: 120 BPM -->\n1-T-o-u-i-I - a,\n<!-- 25% faster - BPM changed to 150 -->\nO S ,\n<!-- 46% slower - BPM changed to 80 -->\nT-u P - p", vec![0,0,0,0,7,7,10,10]),
        ];
        for (options, text, indices) in cases {
            let sheet = generate(&midi, &options).unwrap();
            assert_eq!(
                (&*sheet.text, sheet.line_chord_map),
                (text, indices),
                "{options}"
            );
            assert_eq!(sheet.line_chord_spans.len(), text.lines().count());
            for (line, spans) in text.lines().zip(sheet.line_chord_spans) {
                let utf16: Vec<_> = line.encode_utf16().collect();
                for span in spans {
                    assert!(!String::from_utf16(&utf16[span.start..span.end])
                        .unwrap()
                        .trim()
                        .is_empty());
                }
            }
        }
    }

    #[test]
    fn automatic_wrap_never_hides_a_transpose_change() {
        let sheet = generate(
            &timed_chords(),
            &json!({
                "transpose_mode":"multi", "resilience":0, "break_lines_every":2,
                "break_lines_how":"automatically", "show_bpm_changes_as_comments":false
            }),
        )
        .unwrap();
        assert_eq!(transpose_sequence(&sheet.text).unwrap(), [11, -6, -1]);
        assert_eq!(sheet.line_chord_map, [0, 0, 3, 3, 6, 6]);
    }

    fn strikes(notes: &[(u64, u8)]) -> Smf {
        let mut track = Vec::new();
        for &(tick, pitch) in notes {
            for (offset, status) in [(0, 0x90), (10, 0x80)] {
                track.push(Event {
                    tick: tick + offset,
                    kind: EventKind::Channel {
                        status,
                        data: vec![pitch, 80],
                    },
                });
            }
        }
        track.sort_by_key(|e| e.tick);
        Smf {
            format: 0,
            division: 500,
            tracks: vec![track],
        }
    }

    #[test]
    fn sequential_grouping_and_strike_order_are_independent() {
        let midi = strikes(&[(0, 40), (0, 38), (25, 36), (50, 40), (75, 43)]);
        let mut options = json!({"transpose_mode":"none","show_bpm_changes_as_comments":false});
        assert!(generate(&midi, &options)
            .unwrap()
            .text
            .ends_with("[123]-[35]"));
        options["sequential_quantizes"] = json!(true);
        assert!(generate(&midi, &options).unwrap().text.ends_with("[1235]"));
        options["classic_chord_order"] = json!(false);
        assert!(generate(&midi, &options).unwrap().text.ends_with("[3215]"));
    }

    #[test]
    fn excluding_extended_notes_preserves_source_indices_and_headings() {
        let midi = strikes(&[(0, 21), (0, 36), (500, 21), (1000, 34), (1500, 108)]);
        let sheet = generate(
            &midi,
            &json!({
                "transpose_mode":"manual", "manual_transpose_points":[{"chord":1, "value":4}],
                "include_out_of_range":false, "show_bpm_changes_as_comments":false
            }),
        )
        .unwrap();
        assert_eq!(
            sheet.text,
            "Transpose by: 0\n1...\nTranspose by: -4 (-4)\n2"
        );
        assert_eq!(sheet.line_chord_map, [0, 0, 1, 2]);
        assert_eq!(sheet.line_chord_spans[3][0].chord, 2);
    }

    #[test]
    fn chord_spans_keep_utf16_positions_through_tempo_lines_and_wrapping() {
        let sheet = generate(
            &timed_chords(),
            &json!({
                "transpose_mode":"manual",
                "show_bpm_changes_as_comments":true,
                "out_of_range_separator":"🎹"
            }),
        )
        .unwrap();
        let rendered: Vec<_> = sheet
            .text
            .lines()
            .zip(sheet.line_chord_spans)
            .flat_map(|(line, spans)| {
                let text: Vec<_> = line.encode_utf16().collect();
                spans.into_iter().map(move |span| {
                    (
                        span.chord,
                        String::from_utf16(&text[span.start..span.end]).unwrap(),
                    )
                })
            })
            .collect();
        assert_eq!(rendered[0], (0, "[🎹1'Tu🎹o]".into()));
        assert_eq!(rendered[1], (1, "[Ii]".into()));
        assert!(rendered.windows(2).all(|pair| pair[0].0 + 1 == pair[1].0));
    }

    #[test]
    fn overlapping_notes_close_together_and_unreleased_or_drum_notes_are_skipped() {
        let events = [
            (0, 0x90, 60, 100),
            (4, 0x90, 60, 75),
            (4, 0x99, 50, 80),
            (7, 0x90, 60, 55),
            (7, 0x90, 60, 0),
            (9, 0x80, 60, 33),
            (10, 0x90, 61, 50),
            (10, 0x80, 61, 0),
            (11, 0x90, 62, 55),
            (20, 0x89, 50, 0),
        ];
        let track = events
            .into_iter()
            .map(|(tick, status, pitch, velocity)| Event {
                tick,
                kind: EventKind::Channel {
                    status,
                    data: vec![pitch, velocity],
                },
            })
            .collect();
        let midi = Smf {
            format: 0,
            division: 480,
            tracks: vec![track],
        };
        let groups = chords(
            &midi,
            &Options {
                quantize: 0.0,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(
            groups.iter().map(|c| c.pitches[0]).collect::<Vec<_>>(),
            [60, 60, 60]
        );
        let empty = generate(
            &Smf {
                tracks: vec![vec![]],
                ..midi
            },
            &json!({}),
        )
        .unwrap();
        assert_eq!(empty.text, "Transpose by: 0\n");
        assert_eq!(empty.line_chord_map, [0, 0]);
        assert_eq!(empty.line_chord_spans.len(), 2);
        assert!(empty.line_chord_spans.iter().all(Vec::is_empty));
    }
}
