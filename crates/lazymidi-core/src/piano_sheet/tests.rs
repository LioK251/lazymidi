use super::*;
use crate::smf::Event;

fn ch(tick: u64, status: u8, data: &[u8]) -> Event {
    Event {
        tick,
        kind: EventKind::Channel {
            status,
            data: data.to_vec(),
        },
    }
}
fn meta(tick: u64, kind: u8, data: &[u8]) -> Event {
    Event {
        tick,
        kind: EventKind::Meta {
            kind,
            data: data.to_vec(),
        },
    }
}
fn file(division: i16, mut tracks: Vec<Vec<Event>>) -> Vec<u8> {
    for track in &mut tracks {
        track.sort_by_key(|e| e.tick);
        track.push(meta(track.last().map_or(0, |e| e.tick), 0x2f, &[]));
    }
    Smf {
        format: u16::from(tracks.len() > 1),
        division,
        tracks,
    }
    .write()
    .unwrap()
}
fn events(pitches: &[(u64, u64, u8)], channel: u8) -> Vec<Event> {
    let mut result = Vec::new();
    for &(a, b, p) in pitches {
        result.push(ch(a, 0x90 + channel, &[p, 80]));
        result.push(ch(b, 0x80 + channel, &[p, 0]));
    }
    result
}
fn standard(bytes: &[u8]) -> PianoSheet {
    generate(bytes, "A & B _transkun.mid", None, 60, "normal").unwrap()
}

#[test]
fn readable_keeps_repeated_attacks_triplets_and_an_independent_sustain() {
    let mut track = vec![meta(0, 3, b"Right hand")];
    track.extend(events(
        &[
            (0, 1440, 64),
            (0, 260, 72),
            (240, 510, 74),
            (480, 600, 75),
            (600, 720, 75),
            (720, 840, 75),
            (840, 960, 75),
            (960, 1120, 76),
            (1120, 1280, 77),
            (1280, 1440, 78),
            (1440, 1500, 80),
            (1500, 1560, 80),
            (1560, 1620, 80),
            (1620, 1680, 80),
        ],
        0,
    ));
    let bytes = file(480, vec![track]);
    let score = generate(&bytes, "test.mid", None, 60, "readable").unwrap();
    let xml = score.metadata["musicxml"].as_str().unwrap();
    assert_eq!(xml.matches("<pitch>").count(), 14);
    assert_eq!(xml.matches("<actual-notes>3").count(), 3);
    assert_eq!(xml.matches("<type>32nd</type>").count(), 4);
    assert!(xml.contains("<type>half</type><dot/>"));
    assert_eq!(score.playback, bytes);
}

#[test]
fn readable_observes_the_key_and_condenses_visible_tempo_fluctuations() {
    let mut track = vec![
        meta(0, 0x59, &[7, 0]),
        meta(0, 0x51, &[7, 161, 32]),
        meta(240, 0x51, &[7, 161, 32]),
        meta(480, 0x51, &[7, 161, 33]),
        meta(960, 0x51, &[11, 113, 176]),
    ];
    track.extend(events(&[(0, 480, 60), (480, 960, 65), (960, 1440, 67)], 0));
    let bytes = file(480, vec![track]);
    let score = generate(&bytes, "test.mid", None, 60, "readable").unwrap();
    let xml = score.metadata["musicxml"].as_str().unwrap();
    assert!(xml.contains("<step>B</step><alter>1</alter><octave>3</octave>"));
    assert!(xml.contains("<step>E</step><alter>1</alter><octave>4</octave>"));
    assert_eq!(xml.matches("<metronome>").count(), 2);
    assert_eq!(xml.matches("<sound tempo=").count(), 4);
    assert_eq!(score.playback, bytes);
}

#[test]
fn tracks_conductor_and_exact_playback() {
    let mut piano = events(
        &[
            (480, 2400, 48),
            (480, 960, 66),
            (480, 1440, 69),
            (1440, 1600, 67),
            (1600, 1760, 69),
            (1760, 1920, 71),
        ],
        0,
    );
    piano.extend([ch(480, 0xb0, &[64, 92]), ch(2500, 0xb0, &[64, 0])]);
    let bytes = file(
        480,
        vec![
            vec![
                meta(0, 0x51, &[7, 161, 32]),
                meta(0, 0x58, &[4, 2, 24, 8]),
                meta(0, 0x59, &[2, 0]),
                meta(1920, 0x51, &[11, 113, 176]),
                meta(1920, 0x58, &[3, 2, 24, 8]),
            ],
            piano,
            vec![
                ch(0, 0xc1, &[48]),
                ch(0, 0x91, &[72, 80]),
                ch(1920, 0x81, &[72, 0]),
            ],
        ],
    );
    let result = standard(&bytes);
    let xml = result.metadata["musicxml"].as_str().unwrap();
    assert_eq!(xml.matches("<measure number=").count(), 2);
    for mark in [
        "<work-title>A &amp; B</work-title>",
        "<creator type=\"arranger\">lazymidi",
        "<tie type=\"start\"/>",
        "<actual-notes>3</actual-notes>",
        "<fifths>2</fifths>",
        "<beats>3</beats>",
        "<sound tempo=\"80\"/>",
    ] {
        assert!(xml.contains(mark), "{mark}");
    }
    assert_eq!(result.metadata["track_ids"], json!(["1:0"]));
    let parsed = Smf::parse(&result.playback).unwrap();
    assert!(parsed.tracks[2]
        .iter()
        .all(|e| !matches!(e.kind, EventKind::Channel { .. })));
    assert_eq!(parsed.tracks[1], Smf::parse(&bytes).unwrap().tracks[1]);
    let all = generate(
        &bytes,
        "s.mid",
        Some(&["2:1".into(), "1:0".into()]),
        80,
        "fine",
    )
    .unwrap();
    assert_eq!(all.playback, bytes);
}

#[test]
fn performed_grid_keeps_original_playback_and_velocity() {
    let mut track = Vec::new();
    for i in 0..32 {
        let start = (8000 + i * 520 + [0, 10, -8, 6][i as usize % 4]) as u64;
        track.extend(events(
            &[
                (start, start + 495, if i % 2 == 0 { 72 } else { 65 }),
                (start, start + 110, 48),
            ],
            0,
        ));
    }
    let bytes = file(1000, vec![track]);
    let result = standard(&bytes);
    assert_eq!(result.playback, bytes);
    assert!((result.metadata["estimated_tempo"].as_f64().unwrap() - 115.4).abs() < 1.);
    assert_eq!(result.metadata["timing"][0], json!({"beat":0.0,"time":4.0}));
    let xml = result.metadata["musicxml"].as_str().unwrap();
    assert!(xml.contains("<staccato/>"));
    assert!(!xml.contains("<time-modification>"));
    assert!(xml.matches("<rest").count() < 10);
}

#[test]
fn straight_and_triplet_hands_with_crossing_pitches() {
    let mut right = vec![meta(0, 0x59, &[4, 0])];
    let mut left = vec![meta(0, 0x59, &[4, 0])];
    for i in 0..16 {
        let t = 1920 + i * 120;
        right.extend(events(&[(t, t + 108, [68, 75, 80, 83][i as usize % 4])], 0));
    }
    for i in 0..24 {
        let t = i * 160;
        left.extend(events(
            &[(t, t + 144, [49, 56, 61, 64, 61, 56][i as usize % 6])],
            0,
        ));
    }
    let bytes = file(480, vec![right, left]);
    for rhythm in ["normal", "fine"] {
        let result = generate(&bytes, "s.mid", None, 60, rhythm).unwrap();
        let xml = result.metadata["musicxml"].as_str().unwrap();
        assert_eq!(xml.matches("<measure number=").count(), 2);
        assert_eq!(
            xml.matches("<tuplet type=\"start\" number=\"1\" bracket=\"no\"")
                .count(),
            8
        );
        assert_eq!(xml.matches("<actual-notes>3").count(), 24);
        assert_eq!(xml.matches("<pitch>").count(), 40);
        assert!(!xml.contains("<alter>-1</alter>"));
        assert_eq!(result.playback, bytes);
    }
}

#[test]
fn rejects_invalid_files_tracks_and_unreleased_notes() {
    let bytes = file(480, vec![events(&[(0, 480, 60)], 0)]);
    for result in [
        generate(b"bad", "s.mid", None, 60, "fine"),
        generate(&bytes, "s.mid", Some(&[]), 60, "fine"),
        generate(&bytes, "s.mid", None, 120, "fine"),
        generate(&bytes, "s.mid", None, 60, "other"),
    ] {
        assert!(result.is_err());
    }
    let open = file(480, vec![vec![ch(0, 0x90, &[60, 80])]]);
    assert!(generate(&open, "s.mid", None, 60, "normal")
        .err()
        .unwrap()
        .contains("without releases"));
}

#[test]
fn song_titles_hide_only_converter_suffixes() {
    assert_eq!(
        score_title("A melody so beautiful it doesn't feel real_lazymidi.mid"),
        "A melody so beautiful it doesn't feel real"
    );
    assert_eq!(
        score_title("Piano_TRANSKUN_LazyMidi_2_hands.midi"),
        "Piano_2_hands"
    );
    assert_eq!(
        score_title("Piano_lazymidi_remix.mid"),
        "Piano_lazymidi_remix"
    );
    assert_eq!(
        score_title("Piano_lazymidi_import_abcdef012345.mid"),
        "Piano_import_abcdef012345"
    );
}

#[test]
fn assignments_are_stable_through_filtering_and_manual_crossings() {
    let mut left = vec![meta(0, 3, b"Piano_L.H.")];
    left.extend(events(&[(0, 240, 72), (240, 480, 72)], 0));
    let mut right = vec![meta(0, 3, b"R.H.")];
    right.extend(events(&[(0, 480, 48)], 1));
    let bytes = file(480, vec![left, right]);
    let mut prefs = HandSettings::default();
    let map = analyze(&bytes, &prefs).unwrap();
    assert_eq!(map[0], json!(["0:1", 0, 72, 0, 240, "left"]));
    assert_eq!(map[1], json!(["0:3", 0, 72, 240, 480, "left"]));
    assert_eq!(map[2][5], "right");
    prefs.overrides.insert("0:3".into(), Hand::Right);
    let full = analyze(&bytes, &prefs).unwrap();
    assert_eq!(full[1][5], "right");
    let score = generate_with_hands(
        &bytes,
        "Piano_lazymidi.mid",
        Some(&["0:0".into()]),
        &prefs,
        "readable",
    )
    .unwrap();
    assert_eq!(score.metadata["hands"]["notes"], json!([map[0], full[1]]));
    let xml = score.metadata["musicxml"].as_str().unwrap();
    assert!(xml.contains("<work-title>Piano</work-title>"));
    assert!(xml.contains("<staff>2</staff>"));
    assert!(xml.contains("<staff>1</staff>"));
}

#[test]
fn split_preserves_pedal_timing_and_non_piano_tracks_once() {
    let mut piano = vec![
        meta(0, 0x51, &[7, 161, 32]),
        ch(0, 0xb0, &[64, 127]),
        ch(600, 0xb0, &[64, 0]),
    ];
    piano.extend(events(&[(0, 480, 36), (26, 480, 71), (240, 480, 79)], 0));
    let mut other = vec![ch(0, 0xc1, &[48])];
    other.extend(events(&[(23, 460, 55)], 1));
    let bytes = file(480, vec![piano, other.clone()]);
    let mut prefs = HandSettings::default();
    let map = analyze(&bytes, &prefs).unwrap();
    assert_eq!(map.as_array().unwrap().len(), 3);
    assert_eq!(map[0][5], "left");
    assert_eq!(map[1][5], "right");
    prefs
        .overrides
        .insert(map[1][0].as_str().unwrap().to_owned(), Hand::Left);
    let result = Smf::parse(&split_midi(&bytes, &prefs).unwrap()).unwrap();
    let input = Smf::parse(&bytes).unwrap();
    assert_eq!(result.format, 1);
    assert_eq!(result.tracks.len(), 4);
    assert_eq!(result.tracks[3], input.tracks[1]);
    assert_eq!(
        result.tracks[0],
        vec![meta(0, 0x51, &[7, 161, 32]), meta(600, 0x2f, &[])]
    );
    assert_eq!(result.tracks[1][0], meta(0, 3, b"Right Hand"));
    assert_eq!(result.tracks[1][1], ch(240, 0x90, &[79, 80]));
    assert_eq!(result.tracks[2][0], meta(0, 3, b"Left Hand"));
    assert_eq!(result.tracks[2][1], ch(0, 0xb0, &[64, 127]));
    assert_eq!(result.tracks[2][3], ch(26, 0x90, &[71, 80]));
    assert_eq!(result.tracks[2][5], ch(480, 0x80, &[71, 0]));
    assert_eq!(result.tracks[2][6], ch(600, 0xb0, &[64, 0]));
    let split = result.write().unwrap();
    for selected in ["1:0", "2:0"] {
        let score = generate(
            &split,
            "hands.mid",
            Some(&[selected.into()]),
            60,
            "readable",
        )
        .unwrap();
        let playback = Smf::parse(&score.playback).unwrap();
        let pedals: Vec<_> = playback
            .tracks
            .iter()
            .flatten()
            .filter(|e| matches!(e.kind, EventKind::Channel { status: 0xb0, .. }))
            .cloned()
            .collect();
        assert_eq!(pedals, [ch(0, 0xb0, &[64, 127]), ch(600, 0xb0, &[64, 0])]);
    }
    assert!(split_midi(&file(480, vec![other]), &prefs).is_err());
}
