use super::{
    layout::{self, Bar, Piece},
    rhythm::Slot,
    Change, DIV,
};
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Spelling {
    step: usize,
    alter: i8,
    octave: i8,
}
const NATURAL: [i16; 7] = [0, 2, 4, 5, 7, 9, 11];
const STEPS: [char; 7] = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];

fn key_alter(fifths: i8, step: usize) -> i8 {
    let order = if fifths < 0 {
        [6, 2, 5, 1, 4, 0, 3]
    } else {
        [3, 0, 4, 1, 5, 2, 6]
    };
    if order[..usize::from(fifths.unsigned_abs())].contains(&step) {
        fifths.signum()
    } else {
        0
    }
}

fn pitch_name(pitch: u8, fifths: i8) -> Spelling {
    let pc = usize::from(pitch % 12);
    // Prefer scale degrees, including B-sharp and C-flat across octave boundaries.
    for (step, natural) in NATURAL.iter().enumerate() {
        let alter = key_alter(fifths, step);
        let relative = i16::from(pitch) - natural - i16::from(alter);
        if relative % 12 == 0 {
            return Spelling {
                step,
                alter,
                octave: (relative / 12 - 1) as i8,
            };
        }
    }
    let step = if fifths > 0 {
        [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6][pc]
    } else if fifths < 0 {
        [0, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 6][pc]
    } else {
        [0, 0, 1, 2, 2, 3, 3, 4, 4, 5, 6, 6][pc]
    };
    Spelling {
        step,
        alter: (pc as i16 - NATURAL[step]) as i8,
        octave: (pitch / 12) as i8 - 1,
    }
}

type Names = Vec<Vec<Spelling>>;

fn spell(slots: &[Slot], keys: &BTreeMap<i32, (i8, bool)>) -> Names {
    let key_at = |time| keys.range(..=time).next_back();
    let mut names: Names = slots
        .iter()
        .map(|s| {
            let fifths = key_at(s.start).map_or(0, |(_, v)| v.0);
            s.pitches.iter().map(|&p| pitch_name(p, fifths)).collect()
        })
        .collect();
    for i in 1..slots.len().saturating_sub(1) {
        let (prev, n, next) = (&slots[i - 1], &slots[i], &slots[i + 1]);
        if [prev, n, next]
            .iter()
            .any(|s| s.pitches.len() != 1 || s.end - s.start > DIV / 2)
            || prev.end != n.start
            || n.end != next.start
            || prev.pitches != next.pitches
            || n.pitches[0].checked_add(1) != Some(next.pitches[0])
        {
            continue;
        }
        let Some((tick, key)) = key_at(prev.start) else {
            continue;
        };
        let target = names[i + 1][0];
        if key_at(next.start).map(|(at, _)| at) != Some(tick)
            || target.step != names[i][0].step
            || target.alter != key_alter(key.0, target.step)
        {
            continue;
        }
        let step = (target.step + 6) % 7;
        let octave = target.octave - i8::from(target.step == 0);
        let pitch = (i16::from(octave) + 1) * 12 + NATURAL[step];
        let alter = i16::from(n.pitches[0]) - pitch;
        if (-2..=2).contains(&alter) {
            names[i][0] = Spelling {
                step,
                octave,
                alter: alter as i8,
            };
        }
    }
    names
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}' => out.push(c),
            _ => {}
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
struct Clef {
    sign: char,
    octave: i8,
}
const TREBLE: Clef = Clef {
    sign: 'G',
    octave: 0,
};
const BASS: Clef = Clef {
    sign: 'F',
    octave: 0,
};

fn clefs(bars: &[Bar], names: &[Names; 2]) -> Vec<[Option<Clef>; 2]> {
    let mut changes = vec![[None; 2]; bars.len()];
    if bars.is_empty() {
        return changes;
    }
    changes[0] = [Some(TREBLE), Some(BASS)];
    for hand in 0..2 {
        let mut sounding = Vec::new();
        for (i, bar) in bars.iter().enumerate() {
            let mut count = 0;
            let mut total = 0;
            for index in bar.hands[hand].iter().flatten().filter_map(|p| p.index) {
                for name in &names[hand][index] {
                    let height = i32::from(name.octave) * 7 + 1 + name.step as i32;
                    total += height
                        + if height > 33 {
                            3
                        } else if height < 24 {
                            -3
                        } else {
                            0
                        };
                    count += 1;
                }
            }
            if count != 0 {
                let avg = f64::from(total) / f64::from(count);
                let clef = if avg > 49. {
                    Clef {
                        sign: 'G',
                        octave: 1,
                    }
                } else if avg > 31. {
                    TREBLE
                } else if avg >= 26. {
                    if hand == 0 {
                        TREBLE
                    } else {
                        BASS
                    }
                } else if avg > 10. {
                    BASS
                } else {
                    Clef {
                        sign: 'F',
                        octave: -1,
                    }
                };
                sounding.push((i, clef, avg));
            }
        }
        let mut current = if hand == 0 { TREBLE } else { BASS };
        for (j, &(i, mut pref, avg)) in sounding.iter().enumerate() {
            let mut next = sounding.get(j + 1).map_or(current, |v| v.1);
            if current.octave != 0 && pref.octave != current.octave {
                pref = Clef {
                    sign: current.sign,
                    octave: 0,
                };
                next = pref;
            }
            let distant = (current.sign == 'G' && avg < 19.) || (current.sign == 'F' && avg > 39.);
            if (pref == next || distant || pref.octave != 0) && pref != current {
                changes[i][hand] = Some(pref);
                current = pref;
            }
        }
    }
    changes
}

fn signature(out: &mut String, key: (i8, bool)) {
    write!(
        out,
        "<key><fifths>{}</fifths><mode>{}</mode></key>",
        key.0,
        if key.1 { "minor" } else { "major" }
    )
    .unwrap();
}

fn tempo(out: &mut String, bpm: f64, at: i32, shown: &mut Option<(i32, f64)>) {
    if shown.is_some_and(|(tick, last)| {
        (bpm - last).abs() < last * 0.03 || at - tick < DIV && (bpm - last).abs() < last * 0.15
    }) {
        write!(out, "<sound tempo=\"{bpm}\"/>").unwrap();
        return;
    }
    *shown = Some((at, bpm));
    let bpm = (bpm * 10.).round_ties_even() / 10.;
    write!(out,"<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type><staff>1</staff><sound tempo=\"{bpm}\"/></direction>").unwrap();
}

fn backup(out: &mut String, len: i32) {
    if len > 0 {
        write!(out, "<backup><duration>{len}</duration></backup>").unwrap();
    }
}

fn header(
    out: &mut String,
    index: usize,
    bar: &Bar,
    clefs: [Option<Clef>; 2],
    marks: &BTreeMap<i32, Change>,
    shown: &mut Option<(i32, f64)>,
) {
    let initial = marks.get(&bar.start);
    let key = initial.and_then(|m| m.key);
    if index == 0
        || key.is_some()
        || initial.is_some_and(|m| m.meter.is_some())
        || clefs.iter().any(Option::is_some)
    {
        out.push_str("<attributes>");
        if index == 0 {
            write!(out, "<divisions>{DIV}</divisions>").unwrap();
        }
        if let Some(key) = key {
            signature(out, key);
        }
        if index == 0 || initial.is_some_and(|m| m.meter.is_some()) {
            write!(
                out,
                "<time><beats>{}</beats><beat-type>{}</beat-type></time>",
                bar.meter.0, bar.meter.1
            )
            .unwrap();
        }
        if index == 0 {
            out.push_str("<staves>2</staves><part-symbol top-staff=\"1\" bottom-staff=\"2\">brace</part-symbol>");
        }
        for (h, c) in clefs.into_iter().enumerate() {
            if let Some(c) = c {
                write!(
                    out,
                    "<clef number=\"{}\"><sign>{}</sign><line>{}</line>",
                    h + 1,
                    c.sign,
                    if c.sign == 'G' { 2 } else { 4 }
                )
                .unwrap();
                if c.octave != 0 {
                    write!(out, "<clef-octave-change>{}</clef-octave-change>", c.octave).unwrap();
                }
                out.push_str("</clef>");
            }
        }
        out.push_str("</attributes>");
    }
    if let Some(bpm) = initial
        .and_then(|m| m.tempo)
        .or(if index == 0 { Some(120.) } else { None })
    {
        tempo(out, bpm, bar.start, shown);
    }
    let mut pos = bar.start;
    for (&time, mark) in marks.range((bar.start + 1)..bar.end) {
        if mark.key.is_none() && mark.tempo.is_none() {
            continue;
        }
        write!(
            out,
            "<forward><duration>{}</duration></forward>",
            time - pos
        )
        .unwrap();
        pos = time;
        if let Some(key) = mark.key {
            out.push_str("<attributes>");
            signature(out, key);
            out.push_str("</attributes>");
        }
        if let Some(bpm) = mark.tempo {
            tempo(out, bpm, time, shown);
        }
    }
    backup(out, pos - bar.start);
}

type Signs = BTreeMap<(usize, usize, usize), i8>;

fn accidental_marks(
    voices: &[Vec<Piece>],
    names: &Names,
    keys: &BTreeMap<i32, (i8, bool)>,
) -> Signs {
    let mut ordered: Vec<_> = voices
        .iter()
        .enumerate()
        .flat_map(|(v, voice)| {
            voice
                .iter()
                .enumerate()
                .filter_map(move |(k, p)| p.index.map(|i| (p.start, v, k, i, p.tied_in)))
        })
        .collect();
    ordered.sort_unstable();
    let mut state = BTreeMap::new();
    let mut signs = BTreeMap::new();
    let mut last = None;
    for (start, v, k, index, tied) in ordered {
        let key = keys.range(..=start).next_back();
        let at = key.map(|(&time, _)| time);
        let fifths = key.map_or(0, |(_, v)| v.0);
        if at != last {
            state.clear();
            last = at;
        }
        if tied {
            continue;
        }
        for (p, n) in names[index].iter().enumerate() {
            let prior = state
                .insert((n.step, n.octave), n.alter)
                .unwrap_or_else(|| key_alter(fifths, n.step));
            if n.alter != prior {
                signs.insert((v, k, p), n.alter);
            }
        }
    }
    signs
}

fn note(
    out: &mut String,
    p: &Piece,
    pitches: &[Spelling],
    short: bool,
    voice_no: usize,
    staff: usize,
    mut accidental: impl FnMut(usize) -> Option<i8>,
) {
    for idx in 0..pitches.len().max(1) {
        out.push_str(if p.hide {
            "<note print-object=\"no\">"
        } else {
            "<note>"
        });
        if idx != 0 {
            out.push_str("<chord/>");
        }
        if let Some(n) = pitches.get(idx) {
            write!(out, "<pitch><step>{}</step>", STEPS[n.step]).unwrap();
            if n.alter != 0 {
                write!(out, "<alter>{}</alter>", n.alter).unwrap();
            }
            write!(out, "<octave>{}</octave></pitch>", n.octave).unwrap();
        } else {
            out.push_str(if p.full_rest {
                "<rest measure=\"yes\"/>"
            } else {
                "<rest/>"
            });
        }
        write!(out, "<duration>{}</duration>", p.duration.units).unwrap();
        if p.tied_in {
            out.push_str("<tie type=\"stop\"/>");
        }
        if p.tied_out {
            out.push_str("<tie type=\"start\"/>");
        }
        write!(out, "<voice>{voice_no}</voice>").unwrap();
        if !p.full_rest {
            write!(out, "<type>{}</type>", p.duration.name).unwrap();
            for _ in 0..p.duration.dots {
                out.push_str("<dot/>");
            }
        }
        if let Some(alter) = accidental(idx) {
            let name = match alter {
                -2 => "flat-flat",
                -1 => "flat",
                0 => "natural",
                1 => "sharp",
                _ => "double-sharp",
            };
            write!(out, "<accidental>{name}</accidental>").unwrap();
        }
        if p.duration.triplet {
            out.push_str("<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>");
        }
        if !pitches.is_empty() && !matches!(p.duration.name, "whole" | "breve" | "long" | "maxima")
        {
            write!(out, "<stem>{}</stem>", if p.up { "up" } else { "down" }).unwrap();
        }
        write!(out, "<staff>{staff}</staff>").unwrap();
        if idx == 0 {
            for (b, beam) in p.beams.iter().enumerate() {
                if let Some(beam) = beam {
                    write!(out, "<beam number=\"{}\">{beam}</beam>", b + 1).unwrap();
                }
            }
        }
        if p.tied_in
            || p.tied_out
            || idx == 0 && (p.tuplet_start || p.tuplet_end || short && !p.tied_in)
        {
            out.push_str("<notations>");
            if p.tied_in {
                out.push_str("<tied type=\"stop\"/>");
            }
            if p.tied_out {
                out.push_str("<tied type=\"start\"/>");
            }
            if idx == 0 && p.tuplet_start {
                write!(
                    out,
                    "<tuplet type=\"start\" number=\"1\" bracket=\"{}\" placement=\"{}\"/>",
                    if p.tuplet_beamed { "no" } else { "yes" },
                    if p.up { "above" } else { "below" }
                )
                .unwrap();
            }
            if idx == 0 && p.tuplet_end {
                out.push_str("<tuplet type=\"stop\" number=\"1\"/>");
            }
            if idx == 0 && short && !p.tied_in {
                out.push_str("<articulations><staccato/></articulations>");
            }
            out.push_str("</notations>");
        }
        out.push_str("</note>");
    }
}

pub(super) fn score(
    title: &str,
    staves: &[Vec<Slot>; 2],
    marks: &BTreeMap<i32, Change>,
    end: i32,
) -> Result<String, String> {
    let bars = layout::bars(staves, marks, end)?;
    let keys = marks
        .iter()
        .filter_map(|(&pos, c)| c.key.map(|k| (pos, k)))
        .collect();
    let names = std::array::from_fn(|h| spell(&staves[h], &keys));
    let clefs = clefs(&bars, &names);
    let treble_voices = bars.iter().map(|b| b.hands[0].len()).max().unwrap_or(1);
    let mut out=format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><score-partwise version=\"4.0\"><work><work-title>{}</work-title></work><identification><creator type=\"arranger\">lazymidi</creator></identification><part-list><score-part id=\"P1\"><part-name>Piano</part-name><score-instrument id=\"P1-I1\"><instrument-name>Piano</instrument-name></score-instrument><midi-instrument id=\"P1-I1\"><midi-channel>1</midi-channel><midi-program>1</midi-program></midi-instrument></score-part></part-list><part id=\"P1\">",escaped(title));
    let mut shown = None;
    for (b, bar) in bars.iter().enumerate() {
        write!(out, "<measure number=\"{}\">", b + 1).unwrap();
        header(&mut out, b, bar, clefs[b], marks, &mut shown);
        for hand in 0..2 {
            let voices = &bar.hands[hand];
            let signs = accidental_marks(voices, &names[hand], &keys);
            for (v, voice) in voices.iter().enumerate() {
                if hand != 0 || v != 0 {
                    backup(&mut out, bar.end - bar.start);
                }
                for (k, p) in voice.iter().enumerate() {
                    let pitches = p.index.map_or(&[][..], |i| names[hand][i].as_slice());
                    let short = p.index.is_some_and(|i| staves[hand][i].short);
                    note(
                        &mut out,
                        p,
                        pitches,
                        short,
                        v + 1 + if hand == 1 { treble_voices } else { 0 },
                        hand + 1,
                        |index| signs.get(&(v, k, index)).copied(),
                    );
                }
            }
        }
        out.push_str("</measure>");
    }
    out.push_str("</part></score-partwise>");
    Ok(out)
}
