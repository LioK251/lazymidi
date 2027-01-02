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
fn imported_staves_survive_crossings_channels_and_track_selection() {
    // Close registers, shared channel and a second voice in the top staff.
    let mut top = events(&[(0, 120, 66), (240, 360, 65), (480, 600, 45)], 0);
    top.extend(events(&[(720, 840, 70)], 1));
    let bottom = events(&[(0, 120, 62), (240, 360, 60), (480, 600, 74)], 0);
    let bytes = file(480, vec![vec![], top, bottom]);
    let mut prefs = HandSettings::default();
    let (map, source) = analyze_with_source(&bytes, &prefs).unwrap();
    assert!(source);
    for n in map.as_array().unwrap() {
        let top = n[0].as_str().unwrap().starts_with("1:");
        assert_eq!(n[5], if top { "right" } else { "left" });
    }
    let score = generate_with_hands(
        &bytes,
        "import.mid",
        Some(&["2:0".into()]),
        &prefs,
        "normal",
    )
    .unwrap();
    assert_eq!(score.metadata["hands"]["source_hands"], true);
    assert_eq!(score.metadata["hands"]["notes"][2][5], "left");
    let id = map[2][0].as_str().unwrap().to_owned();
    prefs.overrides.insert(id, Hand::Left);
    assert_eq!(analyze(&bytes, &prefs).unwrap()[2][5], "left");
    prefs.overrides.clear();
    assert_eq!(analyze(&bytes, &prefs).unwrap(), map);
    let split = split_midi(&bytes, &prefs).unwrap();
    let after = analyze(&split, &prefs).unwrap();
    for n in map.as_array().unwrap() {
        assert!(after
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m[2] == n[2] && m[5] == n[5]));
    }
}

#[test]
fn labels_beat_register_and_unmarked_single_parts_use_recognition() {
    let mut left = vec![meta(0, 3, b"L.H.")];
    left.extend(events(&[(0, 120, 79)], 0));
    let right = events(&[(0, 120, 51)], 1);
    let prefs = HandSettings::default();
    let (map, source) = analyze_with_source(&file(480, vec![left, right]), &prefs).unwrap();
    assert!(source);
    assert_eq!(map[0][5], "left");
    assert_eq!(map[1][5], "right");
    let mut voices = events(&[(0, 120, 48), (120, 240, 49), (240, 360, 75)], 2);
    voices.extend(events(&[(0, 120, 73), (120, 240, 72), (240, 360, 50)], 4));
    let (map, source) = analyze_with_source(&file(480, vec![voices]), &prefs).unwrap();
    assert!(source);
    for n in map.as_array().unwrap() {
        assert_eq!(n[5], if n[1] == 2 { "left" } else { "right" });
    }
    let mono = file(480, vec![events(&[(0, 240, 36), (0, 240, 76)], 0)]);
    let (map, source) = analyze_with_source(&mono, &prefs).unwrap();
    assert!(!source);
    assert_eq!(map[0][5], "left");
    assert_eq!(map[1][5], "right");
}

#[test]
fn closely_packed_inner_notes_can_leave_an_octave_beyond_the_little_finger() {
    for pitches in [[72, 73, 74, 75, 84], [36, 45, 46, 47, 48]] {
        let notes = events(&pitches.map(|p| (0, 95, p)), 0);
        let map = analyze(&file(500, vec![notes]), &HandSettings::default()).unwrap();
        assert_eq!(map[0][5], "left");
        assert_eq!(map[4][5], "right");
    }
}

#[test]
fn dense_chords_use_both_hands_even_in_the_extreme_registers() {
    for root in [21, 96] {
        let pitches = [0, 2, 3, 4, 5, 7, 8, 9, 10, 12];
        let mut notes = events(&pitches.map(|p| (0, 300, root + p)), 0);
        notes.extend(events(&[(0, 300, root); 4], 0));
        let bytes = file(500, vec![notes]);
        let map = analyze(&bytes, &HandSettings::default()).unwrap();
        assert_eq!(map.as_array().unwrap().len(), 14);
        for n in map.as_array().unwrap() {
            let lower = n[2].as_u64().unwrap() < u64::from(root + 7);
            assert_eq!(n[5], if lower { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn staggered_melodies_keep_their_rhythm_when_both_lines_turn_near_middle_c() {
    let mut parts = Vec::new();
    for (i, left) in [48, 51, 54, 56, 58, 59, 57, 55, 53, 50]
        .into_iter()
        .enumerate()
    {
        let t = i as u64 * 160;
        parts.extend(events(
            &[(t, t + 150, left), (t + 55, t + 205, 120 - left)],
            0,
        ));
    }
    let map = analyze(&file(500, vec![parts]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        assert_eq!(
            n[5],
            if n[3].as_u64().unwrap() % 160 == 0 {
                "left"
            } else {
                "right"
            },
            "{n}"
        );
    }
}

#[test]
fn a_merged_pair_of_moving_lines_can_cross_without_swapping_parts() {
    let mut merged = Vec::new();
    for step in 0..8 {
        let t = u64::from(step) * 165;
        let mut pitches = [46 + step * 4, 75 - step * 4];
        pitches.sort();
        merged.extend(events(&pitches.map(|p| (t, t + 150, p)), 0));
    }
    let map = analyze(&file(500, vec![merged]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        let ascending = n[2] == 46 + 4 * (n[3].as_u64().unwrap() / 165);
        assert_eq!(n[5], if ascending { "left" } else { "right" }, "{n}");
    }
}

#[test]
fn a_staggered_bass_and_octave_are_one_grip_with_their_original_event_times() {
    let phrase = [
        (0, 1335, 76),
        (10, 978, 33),
        (14, 403, 64),
        (756, 840, 55),
        (757, 841, 57),
        (759, 845, 60),
        (992, 1112, 45),
    ];
    let bytes = file(960, vec![events(&phrase, 0)]);
    let mut prefs = HandSettings::default();
    let map = analyze(&bytes, &prefs).unwrap();
    for &(start, end, pitch) in &phrase {
        let n = map
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n[3] == start)
            .unwrap();
        assert_eq!(n[2], pitch);
        assert_eq!(n[4], end);
        if start < 100 {
            assert_eq!(n[5], if pitch == 33 { "left" } else { "right" }, "{n}");
        }
    }
    let id = map.as_array().unwrap().iter().find(|n| n[2] == 64).unwrap()[0]
        .as_str()
        .unwrap();
    prefs.overrides.insert(id.to_owned(), Hand::Left);
    let edited = analyze(&bytes, &prefs).unwrap();
    assert!(edited
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n[0] == id && n[5] == "left"));
    prefs.overrides.clear();
    assert_eq!(analyze(&bytes, &prefs).unwrap(), map);
}

fn check_phrase(division: i16, left: &[(u64, u64, u8)], right: &[(u64, u64, u8)]) {
    let mut track = events(left, 0);
    track.extend(events(right, 0));
    let map = analyze(&file(division, vec![track]), &HandSettings::default()).unwrap();
    let notes = map.as_array().unwrap();
    assert_eq!(notes.len(), left.len() + right.len());
    for (part, side) in [(left, "left"), (right, "right")] {
        for &(start, end, pitch) in part {
            let n = notes
                .iter()
                .find(|n| n[2] == pitch && n[3] == start)
                .unwrap();
            assert_eq!(n[4], end, "{n}");
            assert_eq!(n[5], side, "{n}");
        }
    }
}

#[test]
fn a_broken_chord_keeps_its_held_note_above_a_moving_bass() {
    let mut right = Vec::new();
    let left = [59, 55, 57, 59].map(|p| {
        let t = right.len() as u64 * 150;
        right.extend([
            (t, t + 600, 67),
            (t + 150, t + 300, 74),
            (t + 300, t + 450, 77),
            (t + 450, t + 600, 74),
        ]);
        (t, t + 600, p)
    });
    check_phrase(500, &left, &right);
    // A moving bass octave has no stationary note to carry the figure.
    let octaves = [36, 38, 40, 38]
        .into_iter()
        .enumerate()
        .flat_map(|(i, p)| {
            let t = i as u64 * 600;
            [(t, t + 600, p), (t, t + 600, p + 12)]
        })
        .collect::<Vec<_>>();
    right.retain(|&(_, _, p)| p != 67);
    for (_, _, p) in &mut right {
        *p -= 19;
    }
    check_phrase(500, &octaves, &right);
}

#[test]
fn a_steady_line_continues_past_the_other_hands_chord_and_release() {
    let line = |pitches: &[u8]| {
        pitches
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let t = i as u64 * 150;
                (t, t + 150, p)
            })
            .collect::<Vec<_>>()
    };
    let bass = line(&[59, 57, 55, 53, 60, 59, 57, 55, 53]);
    let chord = [62, 65, 69].map(|p| (450, 750, p));
    check_phrase(500, &bass, &chord);

    let mut low = [55, 60, 62, 60, 62, 60].repeat(3);
    low.extend([60, 64, 67, 64, 67, 64, 60]);
    let mut high = vec![(2700, 3000, 72)];
    for t in [0, 900, 1800] {
        high.extend([67, 71].map(|p| (t, t + 300, p)));
    }
    check_phrase(500, &line(&low), &high);
}

#[test]
fn a_short_arpeggio_return_is_not_part_of_the_long_chord_below_it() {
    let mut bass = Vec::new();
    let mut melody = Vec::new();
    for t in [0, 900, 1800] {
        if t == 900 {
            bass.extend([40, 45, 49].map(|p| (t, t + 300, p)));
        } else {
            bass.extend([33, 45].map(|p| (t, t + 300, p)));
        }
        for (i, p) in [if t == 0 { 57 } else { 52 }, 64, 61, 64, 57, 61]
            .into_iter()
            .enumerate()
        {
            let at = t + i as u64 * 150;
            melody.push((at, at + 150, p));
        }
    }
    check_phrase(500, &bass, &melody);
}

#[test]
fn a_long_scale_leaves_the_resting_hand_ready_for_a_wide_return() {
    for mirror in [false, true] {
        let key = |p| if mirror { 120 - p } else { p };
        let mut phrase = Vec::new();
        let mut t = 0;
        for p in [67, 66, 67, 62, 59, 62, 59, 62, 55] {
            phrase.push((t, t + 150, key(p)));
            t += 150;
        }
        t += 1050;
        for i in (0..=21).chain([20, 19, 20, 19, 20, 19, 20, 19, 19, 18]) {
            let p = 43 + [0, 2, 4, 5, 7, 9, 11][i % 7] + 12 * (i / 7) as u8;
            phrase.push((t, t + 150, key(p)));
            t += 150;
        }
        let upper = key(76);
        phrase.extend([(t, t + 150, key(48)), (t, t + 150, upper)]);
        for (i, p) in [50, 52, 54, 55, 57, 59, 61].into_iter().enumerate() {
            let start = t + (i as u64 + 1) * 150;
            phrase.push((start, start + 150, key(p)));
        }
        let map = analyze(
            &file(500, vec![events(&phrase, 0)]),
            &HandSettings::default(),
        )
        .unwrap();
        for n in map.as_array().unwrap() {
            let at = n[3].as_u64().unwrap();
            if at >= t - 600 {
                let high = at < t || n[2] == upper;
                assert_eq!(n[5], if high == mirror { "left" } else { "right" }, "{n}");
            }
        }
    }
}

#[test]
fn a_close_five_note_chord_leaves_the_other_hand_ready_for_the_bass() {
    let chord = [72, 74, 76, 80, 84].map(|p| (0, 40, p));
    let bass = [(150, 230, 32), (150, 230, 44)];
    check_phrase(500, &bass, &chord);
    check_phrase(
        500,
        &chord.map(|(a, b, p)| (a, b, 124 - p)),
        &bass.map(|(a, b, p)| (a, b, 124 - p)),
    );
}

#[test]
fn parallel_arpeggios_follow_both_hands_unless_the_bass_is_held() {
    let line = |root: u8, delay: u64| {
        [0, 4, 7, 12, 16, 19, 24, 19, 16, 12, 7, 4, 0]
            .into_iter()
            .enumerate()
            .map(|(i, offset)| {
                let t = 200 + i as u64 * 140;
                (t + delay, t + 125, root + offset)
            })
            .collect::<Vec<_>>()
    };
    for root in [35, 60] {
        check_phrase(500, &line(root, 18), &line(root + 12, 0));
    }
    let mut octaves = line(60, 18);
    octaves.extend(line(72, 0));
    check_phrase(500, &[(0, 2200, 27), (0, 2200, 39)], &octaves);
}

#[test]
fn repeated_arpeggios_keep_two_parallel_octave_voices_through_a_reset() {
    let mut low = Vec::new();
    let mut high = Vec::new();
    for p in [36, 36, 40, 43, 43, 48, 52, 52].repeat(2) {
        let t = low.len() as u64 * 150;
        low.push((t, t + 125, p));
        high.push((t + 18, t + 125, p + 12));
    }
    check_phrase(500, &low, &high);
}

#[test]
fn a_distant_chord_returns_after_a_one_hand_octave_fill() {
    let mut fill = Vec::new();
    let mut chords = Vec::new();
    for (i, p) in [
        28, 28, 30, 32, 33, 35, 37, 39, 40, 39, 37, 35, 33, 32, 30, 28, 28,
    ]
    .into_iter()
    .enumerate()
    {
        let t = i as u64 * 150;
        fill.extend([(t, t + 125, p), (t + 18, t + 125, p + 12)]);
        if i == 0 || i == 16 {
            chords.extend([(t, t + 125, 80), (t, t + 125, 84)]);
        }
    }
    check_phrase(500, &fill, &chords);
    for (_, _, p) in fill.iter_mut().chain(&mut chords) {
        *p = 124 - *p;
    }
    check_phrase(500, &chords, &fill);
}

#[test]
fn alternating_octave_figures_use_one_hand_per_register() {
    let mut hands = [Vec::new(), Vec::new()];
    for (i, p) in [
        36, 40, 43, 40, 55, 59, 62, 59, 38, 41, 45, 41, 57, 60, 64, 60,
    ]
    .into_iter()
    .enumerate()
    {
        let t = i as u64 * 150;
        hands[i / 4 % 2].extend([(t, t + 125, p), (t + 18, t + 125, p + 12)]);
    }
    check_phrase(500, &hands[0], &hands[1]);
}

#[test]
fn a_sustained_bass_keeps_its_hand_while_octaves_move_above_it() {
    for start in [200, 1800] {
        let mut octaves = Vec::new();
        for (i, pitch) in [32, 36, 39, 44, 48].repeat(2).into_iter().enumerate() {
            let t = start + i as u64 * 260;
            octaves.extend([(t, t + 250, pitch), (t + 12, t + 250, pitch + 12)]);
        }
        let end = start + 2650;
        check_phrase(500, &[(0, end, 22)], &octaves);
        for (_, _, p) in &mut octaves {
            *p = 130 - *p;
        }
        check_phrase(500, &octaves, &[(0, end, 108)]);
    }
}

#[test]
fn a_legato_octave_can_move_by_a_fourth_over_an_occupied_hand() {
    for overlap in [42, 75, 100] {
        let mut octaves = Vec::new();
        for (i, pitch) in [39, 43, 46, 51, 55, 58, 63, 58, 55, 51, 46, 43, 39]
            .into_iter()
            .enumerate()
        {
            let t = 200 + i as u64 * 150;
            let end = t + 150 + overlap;
            octaves.extend([(t, end, pitch), (t, end, pitch + 12)]);
        }
        check_phrase(500, &[(0, 2300, 22)], &octaves);
    }
}

#[test]
fn a_distant_released_octave_does_not_pull_a_parallel_arpeggio_into_one_hand() {
    let mut left = Vec::new();
    let mut right = vec![(0, 180, 55), (0, 180, 67)];
    for (i, pitch) in [28, 32, 35, 40, 44, 47, 44, 40, 35, 32]
        .into_iter()
        .enumerate()
    {
        let t = 200 + i as u64 * 128;
        left.push((t, t + 110, pitch));
        right.push((t, t + 110, pitch + 12));
    }
    check_phrase(500, &left, &right);
}

#[test]
fn only_wide_unaccompanied_arpeggios_trade_pairs_of_notes() {
    for mirror in [false, true] {
        for fourth in [67, 79] {
            let pitches = [60, 67, 75, fourth, 62, 67, 74, 67].repeat(2);
            let mut hands = [Vec::new(), Vec::new()];
            for (i, &p) in pitches.iter().chain([60].iter()).enumerate() {
                let t = i as u64 * 150;
                let side = usize::from((i % 4 >= 2) != mirror);
                hands[side].push((t, t + 150, if mirror { 120 - p } else { p }));
            }
            check_phrase(500, &hands[0], &hands[1]);
        }
    }
    let small = [68, 72, 75, 72].repeat(4);
    let notes: Vec<_> = small
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let t = i as u64 * 150;
            (t, t + 150, p)
        })
        .collect();
    check_phrase(500, &[], &notes);
}

#[test]
fn a_releasing_finger_does_not_force_the_other_hand_across_a_bass_octave() {
    for overlap in [0, 35, 80] {
        check_phrase(
            960,
            &[
                (1100, 1550, 34),
                (1400, 1700 + overlap, 46),
                (1700, 2350, 30),
                (1700, 2350, 42),
            ],
            &[(0, 1660, 72)],
        );
    }
}

#[test]
fn an_octave_can_shift_or_release_its_outer_finger_to_continue_the_line() {
    check_phrase(
        960,
        &[(0, 130, 31)],
        &[(0, 355, 86), (320, 440, 73), (320, 440, 85)],
    );
    check_phrase(
        960,
        &[
            (0, 100, 39),
            (200, 475, 29),
            (200, 280, 41),
            (440, 560, 42),
            (860, 1260, 41),
        ],
        &[(860, 1260, 68)],
    );
    check_phrase(
        500,
        &[(1320, 1560, 38)],
        &[
            (0, 580, 74),
            (20, 560, 62),
            (520, 1000, 73),
            (540, 660, 61),
            (940, 1440, 74),
            (940, 1800, 62),
        ],
    );
}

#[test]
fn parallel_chords_keep_their_fingering_as_the_outer_notes_move() {
    check_phrase(
        960,
        &[(570, 650, 65), (910, 1000, 65)],
        &[
            (0, 350, 81),
            (0, 580, 86),
            (0, 1420, 93),
            (1290, 1820, 82),
            (1290, 1730, 86),
            (1290, 1780, 94),
        ],
    );
}

#[test]
fn a_short_tail_after_a_rest_does_not_reverse_the_next_phrase() {
    check_phrase(
        500,
        &[(0, 2100, 33), (0, 2800, 40)],
        &[(0, 3000, 49), (0, 1650, 64), (2930, 3160, 64)],
    );
    check_phrase(
        960,
        &[(0, 2800, 34), (5430, 5880, 53)],
        &[(0, 3970, 50), (3880, 4190, 65), (5430, 6460, 69)],
    );
}

#[test]
fn the_melody_can_leave_an_old_hold_to_continue_a_descending_line() {
    check_phrase(
        500,
        &[(2360, 2480, 67)],
        &[(0, 2100, 91), (1720, 1920, 83), (1940, 2920, 78)],
    );
}

#[test]
fn the_resting_hand_does_not_interrupt_a_rapid_broken_octave() {
    check_phrase(
        500,
        &[(13, 53, 50), (339, 401, 60), (357, 402, 55)],
        &[
            (0, 55, 69),
            (93, 125, 81),
            (171, 236, 69),
            (260, 307, 81),
            (327, 399, 69),
        ],
    );
}

#[test]
fn a_six_note_attack_cannot_hide_the_highest_hold_on_one_hand() {
    check_phrase(
        960,
        &[(0, 120, 27), (0, 120, 39), (640, 790, 32)],
        &[
            (0, 120, 61),
            (0, 120, 67),
            (0, 120, 72),
            (0, 720, 75),
            (640, 790, 60),
        ],
    );
}

#[test]
fn matching_note_lengths_alone_do_not_justify_a_two_octave_crossing() {
    let phrase = [
        (0, 257, 59),
        (258, 353, 64),
        (564, 665, 67),
        (564, 838, 91),
        (797, 880, 76),
    ];
    let map = analyze(
        &file(960, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap().iter().filter(|n| n[3] == 564) {
        assert_eq!(n[5], if n[2] == 67 { "left" } else { "right" }, "{n}");
    }
}

#[test]
fn an_alternating_inner_voice_stays_together_between_held_notes() {
    let mut left = vec![(0, 1600, 50)];
    for i in 1..=8 {
        left.push((165 * i, 165 * i + 140, if i % 2 == 1 { 57 } else { 60 }));
    }
    check_phrase(500, &left, &[(0, 1600, 69)]);
}

#[test]
fn a_repeated_hold_leaves_the_alternating_line_to_the_other_hand() {
    let bass = [(0, 700, 60), (840, 1010, 60), (980, 1100, 64)];
    let treble = [
        (0, 210, 72),
        (140, 260, 65),
        (280, 400, 67),
        (420, 540, 65),
        (560, 680, 67),
        (700, 820, 65),
        (840, 1400, 72),
    ];
    check_phrase(500, &bass, &treble);
    check_phrase(
        500,
        &treble.map(|(a, b, p)| (a, b, 120 - p)),
        &bass.map(|(a, b, p)| (a, b, 120 - p)),
    );
}

#[test]
fn a_held_chord_leaves_space_for_the_other_hands_inner_voice() {
    let phrase = [(0, 2261, 53), (14, 520, 65), (330, 651, 58), (687, 964, 60)];
    let map = analyze(
        &file(960, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        if n[2] == 53 || n[2] == 65 {
            assert_eq!(n[5], if n[2] == 53 { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn a_wide_opening_run_can_pass_to_the_free_hand() {
    check_phrase(960, &[(0, 480, 54), (540, 1020, 61)], &[(1080, 1560, 70)]);
}

#[test]
fn a_staggered_octave_does_not_pull_the_bass_hand_up_three_octaves() {
    // The thumb arrives just outside the chord window. The bass is still sounding.
    check_phrase(
        500,
        &[(0, 46, 24)],
        &[(18, 200, 61), (18, 200, 64), (18, 200, 72), (36, 200, 60)],
    );
}

#[test]
fn overlapping_thirds_stay_in_the_playing_hand() {
    let mut thirds = Vec::new();
    for i in 0..6 {
        let t = i * 150;
        let p = if i % 2 == 0 { 63 } else { 65 };
        thirds.extend([(t, t + 170, p), (t, t + 170, p + 3)]);
    }
    check_phrase(500, &[], &thirds);
    for (_, _, p) in &mut thirds {
        *p = 120 - *p;
    }
    check_phrase(500, &thirds, &[]);
}

#[test]
fn overlapping_voices_do_not_cross_on_duration_alone() {
    check_phrase(
        960,
        &[(480, 995, 65), (960, 1990, 64)],
        &[(0, 1030, 68), (960, 1475, 75)],
    );
}

#[test]
fn a_staggered_low_note_stays_below_the_next_treble_attack() {
    let notes = [
        (0, 47, 71),
        (55, 102, 75),
        (110, 165, 72),
        (140, 192, 63),
        (165, 212, 76),
        (220, 267, 73),
        (275, 322, 77),
    ];
    let map = analyze(
        &file(500, vec![events(&notes, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        if n[2] == 63 || n[2] == 76 {
            assert_eq!(n[5], if n[2] == 63 { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn a_fast_climb_can_pass_to_the_hand_waiting_over_the_upper_keys() {
    let lower = [(0, 55, 59), (100, 155, 67), (200, 255, 71), (600, 655, 78)];
    let upper = [
        (0, 55, 76),
        (300, 355, 76),
        (400, 455, 79),
        (500, 555, 83),
        (600, 655, 91),
    ];
    check_phrase(500, &lower, &upper);
    check_phrase(
        500,
        &upper.map(|(a, b, p)| (a, b, 120 - p)),
        &lower.map(|(a, b, p)| (a, b, 120 - p)),
    );
}

#[test]
fn paired_voices_can_alternate_between_two_held_notes() {
    check_phrase(
        500,
        &[
            (0, 1200, 60),
            (0, 300, 64),
            (300, 600, 67),
            (600, 900, 64),
            (900, 1200, 67),
        ],
        &[
            (0, 1200, 79),
            (0, 300, 72),
            (300, 600, 76),
            (600, 900, 72),
            (900, 1200, 76),
        ],
    );
}

#[test]
fn an_arpeggio_cannot_skip_the_melody_note_above_a_dyad() {
    let mut right = Vec::new();
    for (i, pitch) in [64, 71, 68, 64].repeat(2).into_iter().enumerate() {
        let t = i as u64 * 120;
        right.push((t, t + 120, pitch));
    }
    check_phrase(
        500,
        &[(0, 240, 57), (0, 240, 60), (480, 720, 57), (480, 720, 60)],
        &right,
    );
}

#[test]
fn a_held_bass_leaves_the_repeated_thumb_to_the_upper_broken_chord() {
    check_phrase(
        500,
        &[(0, 900, 55)],
        &[
            (0, 150, 72),
            (0, 150, 76),
            (150, 300, 67),
            (300, 450, 71),
            (300, 450, 74),
            (450, 600, 67),
            (600, 750, 72),
            (600, 750, 76),
            (750, 900, 67),
        ],
    );
}

#[test]
fn two_moving_voices_keep_their_hands_above_a_held_bass() {
    let mut left = vec![(0, 300, 69), (300, 600, 66), (600, 1800, 67)];
    let mut right = vec![(0, 300, 84), (300, 600, 81)];
    for i in 0..8 {
        let t = 600 + 150 * i as u64;
        left.push((t, t + 150, [71, 72, 74, 72][i % 4]));
        right.push((t, t + 150, [79, 81, 83, 81][i % 4]));
    }
    check_phrase(500, &left, &right);
}

#[test]
fn the_end_of_an_arpeggio_stays_below_the_descending_melody() {
    let line = |keys: [u8; 6]| {
        let mut start = 0;
        keys.map(|key| {
            let note = (start, start + 110, key);
            start += 180;
            note
        })
    };
    check_phrase(
        500,
        &line([62, 66, 69, 73, 69, 66]),
        &line([93, 90, 86, 85, 81, 78]),
    );
}

#[test]
fn walking_octaves_and_repeated_arpeggios_keep_their_voices_in_either_hand() {
    let walking = [39, 51, 41, 53, 44, 56, 41, 53];
    let melody = [63, 68, 60, 63, 68, 60, 63, 68];
    let bass = [32, 36, 39, 41, 44, 41];
    let arpeggio = [48, 51, 56].repeat(4);
    for mirror in [false, true] {
        let line = |pitches: &[u8], step: u64| {
            pitches
                .iter()
                .enumerate()
                .map(|(i, &p)| {
                    let t = i as u64 * step;
                    (t, t + 100, if mirror { 120 - p } else { p })
                })
                .collect::<Vec<_>>()
        };
        for (low, high) in [
            (line(&walking, 165), line(&melody, 165)),
            (line(&bass, 330), line(&arpeggio, 165)),
            (
                line(&bass.map(|p| p - 7), 330),
                line(&[41, 44, 49].repeat(4), 165),
            ),
        ] {
            if mirror {
                check_phrase(500, &high, &low);
            } else {
                check_phrase(500, &low, &high);
            }
        }
    }
}

#[test]
fn a_tiny_release_overlap_does_not_exchange_the_bass_and_treble() {
    let phrase = [
        (0, 487, 81),
        (25, 442, 40),
        (530, 705, 67),
        (531, 609, 64),
        (531, 611, 60),
        (532, 622, 71),
        (541, 753, 76),
        (543, 663, 72),
        (1019, 1557, 81),
        (1032, 1118, 36),
        (1057, 1154, 48),
        (1555, 2269, 64),
        (1555, 2312, 67),
        (1556, 2267, 74),
        (1557, 2093, 76),
        (1560, 2179, 71),
        (2045, 2495, 81),
        (2048, 2447, 40),
    ];
    let map = analyze(
        &file(960, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        let pitch = n[2].as_u64().unwrap();
        if pitch <= 48 || pitch == 81 {
            assert_eq!(n[5], if pitch == 81 { "right" } else { "left" }, "{n}");
        }
    }
}

#[test]
fn a_dense_treble_chord_does_not_put_the_next_bass_in_the_right_hand() {
    let phrase = [
        (0, 62, 60),
        (0, 187, 67),
        (3, 188, 76),
        (4, 95, 69),
        (7, 135, 71),
        (8, 91, 64),
        (10, 584, 72),
        (506, 629, 36),
        (506, 944, 81),
        (1020, 1520, 76),
        (1032, 1524, 69),
        (1035, 1655, 74),
        (1038, 1701, 71),
        (1039, 1791, 67),
        (1044, 1699, 64),
        (1522, 1789, 40),
        (1524, 1877, 81),
        (1531, 1701, 52),
        (2024, 2233, 72),
        (2025, 2237, 67),
        (2026, 2103, 64),
        (2043, 2194, 76),
        (2045, 2193, 69),
    ];
    let map = analyze(
        &file(960, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        let pitch = n[2].as_u64().unwrap();
        if pitch <= 52 || pitch >= 76 {
            assert_eq!(n[5], if pitch >= 76 { "right" } else { "left" }, "{n}");
        }
    }
}

#[test]
fn overloading_a_hand_does_not_free_its_longer_bass_hold() {
    let phrase = [
        (0, 347, 35),
        (3, 925, 40),
        (4, 437, 81),
        (225, 305, 64),
        (225, 516, 71),
        (228, 478, 68),
        (245, 309, 62),
        (290, 483, 76),
        (761, 838, 64),
        (762, 975, 68),
        (778, 929, 71),
        (780, 838, 62),
        (788, 979, 76),
        (1003, 1639, 81),
        (1013, 1238, 76),
        (1046, 1144, 45),
        (1054, 1146, 33),
    ];
    let map = analyze(
        &file(960, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        let pitch = n[2].as_u64().unwrap();
        if pitch <= 45 || pitch >= 68 {
            assert_eq!(n[5], if pitch >= 68 { "right" } else { "left" }, "{n}");
        }
    }
}

#[test]
fn a_held_melody_over_a_rolled_chord_does_not_reverse_the_preceding_hands() {
    let phrase = [
        (0, 50, 53),
        (0, 50, 60),
        (0, 800, 80),
        (660, 750, 35),
        (660, 750, 47),
        (660, 750, 65),
        (660, 850, 74),
        (705, 760, 67),
    ];
    let map = analyze(
        &file(500, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        assert_eq!(
            n[5],
            if n[2].as_u64().unwrap() < 65 {
                "left"
            } else {
                "right"
            },
            "{n}"
        );
        if n[2] == 80 {
            assert_eq!(n[4], 800);
        }
    }
}

#[test]
fn a_held_melody_leaves_the_low_bass_and_its_arpeggio_to_the_free_hand() {
    let phrase = [
        (0, 820, 63),
        (776, 8300, 60),
        (833, 4040, 24),
        (1900, 2570, 43),
        (2640, 3100, 51),
        (2690, 4030, 43),
    ];
    for down in [0, 2] {
        let shifted = phrase.map(|(start, end, p)| (start, end, p - down));
        let map = analyze(
            &file(500, vec![events(&shifted, 0)]),
            &HandSettings::default(),
        )
        .unwrap();
        for n in map.as_array().unwrap() {
            let melody = n[3].as_u64().unwrap() < 833;
            assert_eq!(n[5], if melody { "right" } else { "left" }, "{n}");
            if n[2] == 60 - down {
                assert_eq!(n[4], 8300);
            }
        }
    }
}

#[test]
fn a_short_overlap_does_not_send_the_left_hand_up_and_back_within_a_single_chord() {
    let phrase = [
        (0, 980, 79),
        (90, 175, 65),
        (502, 622, 47),
        (525, 937, 55),
        (535, 621, 74),
        (581, 669, 67),
        (587, 664, 65),
        (879, 1115, 74),
        (936, 1024, 65),
        (936, 1024, 67),
        (968, 1204, 50),
    ];
    let map = analyze(
        &file(960, vec![events(&phrase, 0)]),
        &HandSettings::default(),
    )
    .unwrap();
    for n in map.as_array().unwrap() {
        if n[3].as_u64().unwrap() >= 879 {
            assert_eq!(n[5], if n[2] == 50 { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn a_repeating_broken_chord_stays_together_beneath_a_moving_melody() {
    let melody: &[&[u8]] = &[
        &[68],
        &[70],
        &[68, 71],
        &[70],
        &[68],
        &[70],
        &[68, 71],
        &[],
        &[],
        &[],
        &[71, 75, 83],
        &[],
        &[73, 85],
    ];
    for mirror in [false, true] {
        let mut phrase = Vec::new();
        for (i, upper) in melody.iter().enumerate() {
            let lower: &[u8] = if i % 2 == 0 { &[56, 59] } else { &[63] };
            let t = i as u64 * 113;
            for (j, &p) in lower.iter().chain(upper.iter()).enumerate() {
                phrase.push((t + j as u64, t + 100, if mirror { 120 - p } else { p }));
            }
        }
        let map = analyze(
            &file(500, vec![events(&phrase, 0)]),
            &HandSettings::default(),
        )
        .unwrap();
        for n in map.as_array().unwrap() {
            let pitch = n[2].as_u64().unwrap();
            let left = if mirror { pitch < 57 } else { pitch <= 63 };
            assert_eq!(n[5], if left { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn an_unaccompanied_broken_fifth_does_not_switch_hands_mid_pattern() {
    for (low, hand) in [(60, "right"), (48, "left")] {
        let mut track = Vec::new();
        for i in 0..8 {
            let t = i * 175;
            let p = if i % 2 == 0 { low } else { low + 7 };
            track.extend(events(&[(t, t + 160, p)], 0));
        }
        let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
        assert!(
            map.as_array().unwrap().iter().all(|n| n[5] == hand),
            "{map}"
        );
    }
}

#[test]
fn an_unaccompanied_melody_keeps_its_hand_through_turns_and_wider_steps() {
    let phrase = [
        (72, 1),
        (71, 1),
        (72, 2),
        (67, 2),
        (68, 2),
        (72, 1),
        (71, 1),
        (72, 2),
        (74, 2),
        (67, 2),
        (72, 1),
        (71, 1),
        (72, 2),
        (74, 2),
        (65, 1),
        (67, 1),
        (68, 4),
        (67, 1),
        (65, 1),
        (63, 1),
        (72, 1),
    ];
    for mirror in [false, true] {
        let mut t = 0;
        let mut track = Vec::new();
        for (note, length) in phrase {
            let pitch = if mirror { 120 - note } else { note };
            let end = t + 195 * length;
            track.extend(events(&[(t, end, pitch)], 0));
            t = end;
        }
        let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
        for n in map.as_array().unwrap() {
            assert_eq!(n[5], if mirror { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn a_new_lower_entry_does_not_reverse_two_voices_in_the_treble() {
    let mut track = Vec::new();
    for (step, length, pitch) in [
        (0, 1, 63),
        (0, 2, 69),
        (1, 1, 65),
        (2, 1, 67),
        (2, 2, 70),
        (3, 1, 69),
        (4, 3, 70),
        (4, 1, 79),
        (5, 1, 77),
        (6, 2, 79),
        (7, 1, 63),
        (8, 1, 65),
        (8, 2, 71),
        (9, 1, 67),
        (10, 1, 68),
        (10, 2, 72),
        (11, 1, 67),
        (12, 1, 65),
        (12, 1, 74),
        (13, 1, 63),
        (13, 1, 75),
        (14, 2, 62),
        (14, 6, 77),
        (16, 1, 72),
        (17, 1, 71),
        (18, 4, 72),
    ] {
        track.extend(events(&[(step * 195, (step + length) * 195, pitch)], 0));
    }
    let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        if (7..=14).contains(&(n[3].as_u64().unwrap() / 195)) {
            let upper = n[2].as_u64().unwrap() > 70;
            assert_eq!(n[5], if upper { "right" } else { "left" }, "{n}");
        }
    }
}

#[test]
fn a_line_crossing_a_repeated_note_keeps_its_hand_on_the_return() {
    for period in [150, 340, 480] {
        for mirror in [false, true] {
            let pitch = |p: u8| if mirror { 120 - p } else { p };
            let mut track = Vec::new();
            for (i, p) in [76, 72, 69, 65, 60, 57, 60, 65, 69, 72, 76]
                .into_iter()
                .enumerate()
            {
                let t = i as u64 * period;
                track.extend(events(&[62, p].map(|n| (t, t + period - 10, pitch(n))), 0));
            }
            let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
            for n in map.as_array().unwrap() {
                let left = (n[2] == pitch(62)) != mirror;
                assert_eq!(
                    n[5],
                    if left { "left" } else { "right" },
                    "{period} ms, {n}"
                );
            }
        }
    }
}

#[test]
fn tempo_changes_determine_whether_one_hand_can_travel_in_time() {
    let phrase = events(&[(0, 60, 76), (400, 460, 100), (800, 860, 76)], 0);
    let prefs = HandSettings::default();
    let slow = analyze(&file(500, vec![phrase.clone()]), &prefs).unwrap();
    assert!(slow.as_array().unwrap().iter().all(|n| n[5] == "right"));
    let faster = meta(60, 0x51, &[1, 134, 160]);
    let fast = analyze(&file(500, vec![vec![faster], phrase]), &prefs).unwrap();
    assert_eq!(fast[0][5], "left");
    assert_eq!(fast[1][5], "right");
    assert_eq!(fast[2][5], "left");
}

#[test]
fn repeated_chords_leave_a_free_hand_for_the_next_phrase() {
    let mut left = vec![meta(0, 3, b"LH")];
    let mut right = vec![meta(0, 3, b"RH")];
    for i in 0..4 {
        let t = 6000 + i * 200;
        left.extend(events(&[(t, t + 180, 36)], 0));
        right.extend(events(&[(t, t + 180, 65)], 0));
    }
    let track = events(
        &[
            (0, 80, 60),
            (2000, 2080, 60),
            (4000, 4080, 60),
            (7100, 7170, 60),
            (7250, 7320, 84),
            (7400, 7470, 60),
        ],
        0,
    );
    let map = analyze(
        &file(500, vec![left, right, track]),
        &HandSettings::default(),
    )
    .unwrap();
    assert_eq!(map[11][5], "left");
    assert_eq!(map[12][5], "right");
    assert_eq!(map[13][5], "left");
}

#[test]
fn a_free_hand_catches_fast_leaps_and_alternating_octaves() {
    let prefs = HandSettings::default();
    for (upper, expected) in [(83, "right"), (92, "left")] {
        let jumps = events(&[(0, 900, 59), (0, 900, upper), (30, 900, 75)], 0);
        let map = analyze(&file(500, vec![jumps]), &prefs).unwrap();
        assert_eq!(map[0][5], "left");
        assert_eq!(map[1][5], "right");
        assert_eq!(map[2][5], expected);
    }
    let leaps = events(&[(0, 80, 60), (150, 230, 84), (300, 380, 60)], 0);
    let bytes = file(500, vec![leaps]);
    let map = analyze(&bytes, &prefs).unwrap();
    assert_eq!(map[0][5], "left");
    assert_eq!(map[1][5], "right");
    assert_eq!(map[2][5], "left");
    assert_eq!(standard(&bytes).metadata["hands"]["notes"], map);
    let mut octaves = Vec::new();
    for (i, p) in [62, 50, 63, 51, 64, 52].into_iter().enumerate() {
        let t = i as u64 * 95;
        octaves.extend(events(&[(t, t + 80, p), (t, t + 80, p + 12)], 0));
    }
    let map = analyze(&file(500, vec![octaves]), &prefs).unwrap();
    for (i, n) in map.as_array().unwrap().iter().enumerate() {
        assert_eq!(n[5], if i % 4 < 2 { "right" } else { "left" });
    }
}

#[test]
fn a_new_chord_uses_two_playable_octaves_even_when_the_old_chord_is_still_held() {
    let mut track = events(&[32, 35, 39, 44, 56].map(|p| (0, 1800, p)), 0);
    track.extend(events(&[59, 63, 68].map(|p| (0, 200, p)), 0));
    track.extend(events(
        &[59, 63, 68, 71, 80, 83, 87, 92].map(|p| (200, 400, p)),
        0,
    ));
    let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        let top_left = if n[3] == 0 { 44 } else { 71 };
        let left = n[2].as_u64().unwrap() <= top_left;
        assert_eq!(n[5], if left { "left" } else { "right" }, "{n}");
    }
}

#[test]
fn impossible_bass_holds_do_not_reverse_the_hands_for_the_next_chords() {
    // The recorded bass can outlast the player's reach. The next six
    // attacks still fit two ordinary grips in the same hand order.
    for release in [450, 2000] {
        let mut track = events(&[25, 37, 49].map(|p| (0, release, p)), 0);
        for (i, pitches) in [
            [52, 56, 61, 64, 68, 73],
            [56, 59, 64, 68, 71, 76],
            [55, 58, 63, 67, 70, 75],
        ]
        .into_iter()
        .enumerate()
        {
            let t = (i as u64 + 1) * 500;
            track.extend(events(&pitches.map(|p| (t, t + 500, p)), 0));
        }
        track.extend(events(&[33, 45, 57].map(|p| (2000, 2500, p)), 0));
        let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
        for t in [0, 500, 1000, 1500, 2000] {
            let mut chord: Vec<_> = map
                .as_array()
                .unwrap()
                .iter()
                .filter(|n| n[3] == t)
                .collect();
            chord.sort_by_key(|n| n[2].as_u64());
            assert_eq!(chord.first().unwrap()[5], "left", "{release}, {t}");
            assert_eq!(chord.last().unwrap()[5], "right", "{release}, {t}");
            for hand in ["left", "right"] {
                let pitches: Vec<_> = chord
                    .iter()
                    .filter(|n| n[5] == hand)
                    .map(|n| n[2].as_u64().unwrap())
                    .collect();
                assert!(
                    pitches.last().unwrap() - pitches.first().unwrap() <= 12,
                    "{pitches:?}"
                );
            }
        }
    }
}

#[test]
fn a_common_tone_stays_in_the_upper_chord_before_a_bass_leap() {
    let mut track = Vec::new();
    for (t, end, pitches) in [
        (0, 125, &[63, 72][..]),
        (0, 250, &[51, 56, 60]),
        (125, 250, &[68]),
        (250, 500, &[51, 55, 61, 63, 70]),
        (500, 750, &[56, 60, 63, 68]),
        (750, 1000, &[39, 51]),
        (1000, 1250, &[44, 56]),
        (1125, 1250, &[68]),
    ] {
        for &p in pitches {
            track.extend(events(&[(t, end, p)], 0));
        }
    }
    let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        let lower = n[2].as_u64().unwrap() < 63;
        assert_eq!(n[5], if lower { "left" } else { "right" }, "{n}");
    }
}

#[test]
fn a_voice_can_play_between_two_keys_of_the_other_hands_repeated_fifth() {
    for mirror in [false, true] {
        let pitch = |p: u8| if mirror { 120 - p } else { p };
        let mut track = Vec::new();
        for (i, p) in [76, 72, 68, 64, 61, 58, 61, 64, 68, 72, 76]
            .into_iter()
            .enumerate()
        {
            let t = i as u64 * 175;
            track.extend(events(&[55, 62, p].map(|q| (t, t + 165, pitch(q))), 0));
        }
        let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
        for n in map.as_array().unwrap() {
            let fifth = n[2] == pitch(55) || n[2] == pitch(62);
            assert_eq!(n[5], if fifth != mirror { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn the_slower_voice_can_cross_a_continuous_broken_chord_and_return() {
    // A bass octave, then two upper notes in the same slow rhythm. The
    // other hand's short dyads and intervening E keep going underneath.
    let phrase = [
        ([45, 57], [69, 73]),
        ([81, 85], [69, 73]),
        ([83, 86], [71, 74]),
        ([85, 88], [73, 76]),
        ([83, 86], [71, 74]),
        ([81, 85], [69, 73]),
        ([40, 52], [68, 71]),
    ];
    // Hold one finger longer at the beginning, middle or end of the crossing.
    for tie in [None, Some(1), Some(2), Some(3), Some(4), Some(5)] {
        let mut track = Vec::new();
        for (i, ([a, b], fast)) in phrase.into_iter().enumerate() {
            let t = i as u64 * 400;
            let end = t + if tie == Some(i) { 800 } else { 400 };
            track.extend(events(&[(t, end, a), (t, t + 400, b)], 0));
            track.extend(events(&fast.map(|p| (t, t + 200, p)), 0));
            track.extend(events(&[(t + 200, t + 400, 64)], 0));
        }
        let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
        for n in map.as_array().unwrap() {
            let slow = n[4].as_u64().unwrap() - n[3].as_u64().unwrap() >= 400;
            assert_eq!(n[5], if slow { "left" } else { "right" }, "{tie:?} {n}");
        }
    }
}

#[test]
fn a_repeated_arpeggio_starts_on_the_same_hand_above_two_held_notes() {
    let mut track = Vec::new();
    for (i, pitches) in [
        [60, 64, 67, 72, 76],
        [60, 62, 69, 74, 77],
        [41, 53, 57, 60, 64],
        [43, 53, 55, 59, 62],
    ]
    .into_iter()
    .flat_map(|chord| [chord; 2])
    .enumerate()
    {
        let t = i as u64 * 2000;
        let [bass, inner, a, b, c] = pitches;
        track.extend(events(
            &[(t, t + 2000, bass), (t + 250, t + 2000, inner)],
            0,
        ));
        for (j, p) in [a, b, c, a, b, c].into_iter().enumerate() {
            let start = t + (j as u64 + 2) * 250;
            track.extend(events(&[(start, start + 250, p)], 0));
        }
    }
    let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        let held = n[3].as_u64().unwrap() % 2000 < 500;
        assert_eq!(n[5], if held { "left" } else { "right" }, "{n}");
    }
}

#[test]
fn a_held_bass_can_pass_a_group_to_the_other_hand_but_pedal_alone_does_not() {
    for release in [375, 1500] {
        let mut bass = vec![meta(0, 3, b"LH"), ch(0, 0xb0, &[64, 127])];
        bass.extend(events(&[(0, release, 48)], 0));
        bass.push(ch(1500, 0xb0, &[64, 0]));
        let mut treble = vec![meta(0, 3, b"RH")];
        treble.extend(events(&[(0, 1500, 67)], 1));
        let mut line = Vec::new();
        for (i, p) in [55, 57, 59, 60, 62, 64, 62, 60, 59, 57, 55]
            .into_iter()
            .enumerate()
        {
            let t = (i as u64 + 1) * 125;
            line.extend(events(&[(t, t + 110, p)], 2));
        }
        let map = analyze(
            &file(500, vec![bass, treble, line]),
            &HandSettings::default(),
        )
        .unwrap();
        let line = &map.as_array().unwrap()[2..];
        for n in line {
            let p = n[2].as_u64().unwrap();
            if release == 375 || p == 55 {
                assert_eq!(n[5], "left", "release {release}, {n}");
            } else if p > 60 {
                assert_eq!(n[5], "right", "{n}");
            }
        }
        assert_eq!(
            line.windows(2).filter(|w| w[0][5] != w[1][5]).count(),
            if release == 375 { 0 } else { 2 }
        );
    }
}

#[test]
fn a_restrike_by_the_other_hand_frees_the_original_finger() {
    let mut left = vec![meta(0, 3, b"LH")];
    left.extend(events(&[(0, 960, 36)], 0));
    let mut right = vec![meta(0, 3, b"RH")];
    right.extend(events(&[(120, 200, 36), (240, 960, 80)], 0));
    let bytes = file(500, vec![left, right, events(&[(480, 600, 64)], 0)]);
    let map = analyze(&bytes, &HandSettings::default()).unwrap();
    assert_eq!(map[3][5], "left");
    assert_eq!(map[0][4], 960);
}

#[test]
fn labelled_and_corrected_holds_guide_unnamed_notes_until_physical_release() {
    let mut bass = vec![meta(0, 3, b"Left Hand"), ch(0, 0xb0, &[64, 127])];
    bass.extend(events(&[(0, 240, 39), (0, 240, 43), (0, 240, 46)], 0));
    bass.push(ch(600, 0xb0, &[64, 0]));
    let melody = events(&[(120, 230, 55), (300, 480, 40)], 0);
    let mut treble = vec![meta(0, 3, b"Right Hand")];
    treble.extend(events(&[(600, 720, 74)], 0));
    let bytes = file(480, vec![bass, melody, treble]);
    let mut prefs = HandSettings::default();
    let original = analyze(&bytes, &prefs).unwrap();
    assert_eq!(original[3][5], "right");
    assert_eq!(original[4][5], "left");
    for note in &original.as_array().unwrap()[..3] {
        prefs
            .overrides
            .insert(note[0].as_str().unwrap().into(), Hand::Right);
    }
    let corrected = analyze(&bytes, &prefs).unwrap();
    assert_eq!(corrected[3][5], "left");
    assert_eq!(corrected[4][5], "right");
    prefs.overrides.clear();
    assert_eq!(analyze(&bytes, &prefs).unwrap(), original);
    prefs.split = 75;
    let custom = analyze(&bytes, &prefs).unwrap();
    assert_eq!(custom[3][5], "left");
    assert_eq!(custom[5][5], "right");
}

#[test]
fn close_staves_with_consistent_relative_parts_survive_a_written_crossing() {
    let part = |pitches: [u8; 6]| {
        pitches
            .into_iter()
            .enumerate()
            .flat_map(|(i, p)| {
                let t = i as u64 * 160;
                events(&[(t, t + 150, p)], 0)
            })
            .collect::<Vec<_>>()
    };
    // The pitch medians tie. The second staff is upper on five of six attacks.
    let top = part([61, 63, 65, 67, 55, 69]);
    let bottom = part([59, 61, 63, 65, 73, 67]);
    let (map, source) =
        analyze_with_source(&file(500, vec![bottom, top]), &HandSettings::default()).unwrap();
    assert!(source);
    assert_eq!(map[4][5], "left");
    assert_eq!(map[10][5], "right");
}

#[test]
fn only_an_unplayable_inferred_attack_can_borrow_the_idle_hand() {
    let mut bass = events(&[(0, 100, 48), (125, 225, 50), (250, 350, 52)], 0);
    bass.extend(events(&[29, 41, 48, 53, 57, 60].map(|p| (375, 750, p)), 0));
    let upper = events(&[(0, 100, 72), (125, 225, 74), (250, 350, 76)], 1);
    let bytes = file(500, vec![bass.clone(), upper.clone()]);
    let mut prefs = HandSettings::default();
    let (map, source) = analyze_with_source(&bytes, &prefs).unwrap();
    assert!(source);
    for (i, n) in map.as_array().unwrap().iter().enumerate() {
        assert_eq!(n[5], if i < 5 { "left" } else { "right" }, "{n}");
    }
    let id = map[6][0].as_str().unwrap().to_owned();
    prefs.overrides.insert(id, Hand::Left);
    assert_eq!(analyze(&bytes, &prefs).unwrap()[6][5], "left");
    prefs.overrides.clear();
    assert_eq!(analyze(&bytes, &prefs).unwrap(), map);

    let mut occupied = upper.clone();
    occupied.extend(events(&[(360, 750, 76)], 1));
    let busy = analyze(&file(500, vec![bass.clone(), occupied]), &prefs).unwrap();
    assert!(busy.as_array().unwrap()[..9].iter().all(|n| n[5] == "left"));

    bass.insert(0, meta(0, 3, b"Piano LH"));
    let labelled = analyze(&file(500, vec![bass, upper]), &prefs).unwrap();
    assert!(labelled.as_array().unwrap()[..9]
        .iter()
        .all(|n| n[5] == "left"));
}

#[test]
fn matching_staff_names_resolve_a_crossing_only_when_both_parts_fit() {
    let staff = |name: &[u8], pitches: &[u8]| {
        let mut track = vec![meta(0, 3, name)];
        for (i, &pitch) in pitches.iter().enumerate() {
            let t = i as u64 * 150;
            track.extend(events(&[(t, t + 130, pitch)], 0));
        }
        track
    };
    let top = staff(b"Upper:", &[65, 62, 59, 56]);
    let bottom = staff(b"lower:2", &[56, 59, 62, 65]);
    let bytes = file(500, vec![bottom, top]);
    let mut prefs = HandSettings::default();
    let (map, source) = analyze_with_source(&bytes, &prefs).unwrap();
    assert!(source);
    assert_eq!(map[3][5], "left");
    assert_eq!(map[7][5], "right");
    prefs.split = 62;
    let (map, source) = analyze_with_source(&bytes, &prefs).unwrap();
    assert!(!source);
    assert_eq!(map[3][5], "right");
    assert_eq!(map[7][5], "left");

    // A score can put the other hand's crossing notes on the upper staff.
    let mut mixed = staff(b"up", &[69, 71, 73, 71]);
    mixed.extend(staff(b"", &[85, 86, 88, 86]).into_iter().skip(1));
    let bass = staff(b"down", &[45, 45, 40, 40]);
    let (_, source) =
        analyze_with_source(&file(500, vec![mixed, bass]), &HandSettings::default()).unwrap();
    assert!(!source);
}

#[test]
fn unrelated_piano_tracks_do_not_force_a_staff_split() {
    let unison = events(&[(0, 120, 43), (240, 360, 79)], 0);
    let merged = events(
        &[(0, 120, 36), (0, 120, 72), (240, 360, 48), (240, 360, 84)],
        1,
    );
    let distant = events(&[(960, 1080, 72), (1200, 1320, 76)], 1);
    let staggered = events(
        &[(0, 230, 36), (12, 208, 75), (240, 480, 43), (250, 480, 81)],
        1,
    );
    let prefs = HandSettings::default();
    for tracks in [
        vec![unison.clone(), unison.clone()],
        vec![unison.clone(), merged],
        vec![events(&[(0, 120, 37), (240, 440, 71)], 0), staggered],
        vec![
            events(
                &[(0, 120, 24), (240, 360, 88), (480, 600, 26), (720, 840, 90)],
                0,
            ),
            events(
                &[(0, 120, 85), (240, 360, 52), (480, 600, 88), (720, 840, 55)],
                0,
            ),
        ],
        vec![unison, distant],
    ] {
        let (map, source) = analyze_with_source(&file(480, tracks), &prefs).unwrap();
        assert!(!source);
        for note in map.as_array().unwrap() {
            assert_eq!(
                note[5],
                if note[2].as_u64().unwrap() < 60 {
                    "left"
                } else {
                    "right"
                }
            );
        }
    }
}

#[test]
fn multiple_pianos_keep_their_own_staff_pairs() {
    let parts = [(0, 72), (0, 66), (2, 54), (2, 60)]
        .map(|(channel, pitch)| events(&[(0, 120, pitch)], channel));
    let (map, source) =
        analyze_with_source(&file(480, parts.into()), &HandSettings::default()).unwrap();
    assert!(source);
    for n in map.as_array().unwrap() {
        assert_eq!(
            n[5],
            if n[2] == 72 || n[2] == 60 {
                "right"
            } else {
                "left"
            }
        );
    }
}

#[test]
fn split_preserves_mixed_programs_crossings_bends_and_duplicate_notes() {
    let mut track = vec![
        ch(0, 0xc0, &[40]),
        ch(120, 0xc0, &[0]),
        ch(145, 0xb0, &[64, 127]),
        ch(315, 0xe0, &[4, 88]),
        ch(500, 0xb0, &[64, 0]),
    ];
    track.extend(events(
        &[
            (0, 120, 72),
            (120, 440, 71),
            (120, 420, 48),
            (180, 330, 64),
            (180, 330, 64),
            (230, 390, 64),
        ],
        0,
    ));
    let bytes = file(
        480,
        vec![
            track,
            events(&[(0, 240, 56)], 1),
            events(&[(0, 240, 36)], 9),
        ],
    );
    let mut prefs = HandSettings::default();
    let map = analyze(&bytes, &prefs).unwrap();
    let rows = map.as_array().unwrap();
    assert_eq!(rows.len(), 6);
    assert_ne!(rows[0][0], rows[1][0]);
    for (note, hand) in rows.iter().zip([
        Hand::Left,
        Hand::Right,
        Hand::Right,
        Hand::Right,
        Hand::Left,
    ]) {
        prefs
            .overrides
            .insert(note[0].as_str().unwrap().into(), hand);
    }
    let expected = analyze(&bytes, &prefs).unwrap();
    let score = generate_with_hands(&bytes, "mixed.mid", None, &prefs, "normal").unwrap();
    assert_eq!(score.metadata["hands"]["notes"], expected);
    let split = split_midi(&bytes, &prefs).unwrap();
    let owners = |map: &Value| {
        let mut events = map
            .as_array()
            .unwrap()
            .iter()
            .map(|n| serde_json::to_string(&n.as_array().unwrap()[1..]).unwrap())
            .collect::<Vec<_>>();
        events.sort();
        events
    };
    assert_eq!(
        owners(&analyze(&split, &HandSettings::default()).unwrap()),
        owners(&expected)
    );
    let controls = |bytes: &[u8]| {
        let mut result = Smf::parse(bytes)
            .unwrap()
            .tracks
            .into_iter()
            .flatten()
            .filter(|e| matches!(e.kind, EventKind::Channel { status, .. } if status >= 0xb0))
            .collect::<Vec<_>>();
        result.sort_by_key(|e| e.tick);
        result
    };
    assert_eq!(controls(&split), controls(&bytes));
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
    // A left-hand 71 cannot share the sustained 36. A second correction pins both.
    let crossed = analyze(&bytes, &prefs).unwrap();
    assert_eq!(crossed[0][5], "right");
    assert_eq!(crossed[1][5], "left");
    assert_eq!(crossed[2][5], "left");
    prefs
        .overrides
        .insert(map[0][0].as_str().unwrap().to_owned(), Hand::Left);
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

#[test]
fn alternating_intervals_respect_edits_and_a_later_bass_entry() {
    let line = [0, 2, 4, 5, 7, 9, 11, 12, 11, 9, 7, 5, 4, 2, 0].repeat(2);
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for (i, p) in line.into_iter().enumerate() {
        let t = i as u64 * 260;
        lower.push((t, t + 110, 63 + p));
        upper.push((t + 130, t + 250, 63 + p + if p == 12 { 12 } else { 8 }));
    }
    check_phrase(500, &lower, &upper);
    let mirror = |notes: &[(u64, u64, u8)]| {
        notes
            .iter()
            .map(|&(a, b, p)| (a, b, 120 - p))
            .collect::<Vec<_>>()
    };
    check_phrase(500, &mirror(&upper), &mirror(&lower));

    let mut track = events(&lower, 0);
    track.extend(events(&upper, 0));
    let bytes = file(500, vec![track.clone()]);
    let mut settings = HandSettings::default();
    let map = analyze(&bytes, &settings).unwrap();
    assert_eq!(map[30][5], "left");
    settings
        .overrides
        .insert(map[30][0].as_str().unwrap().to_owned(), Hand::Right);
    assert_eq!(analyze(&bytes, &settings).unwrap()[30][5], "right");

    track.extend(events(&[(2080, 8000, 36)], 0));
    let map = analyze(&file(500, vec![track]), &HandSettings::default()).unwrap();
    for n in map.as_array().unwrap() {
        if n[3].as_u64().unwrap() >= 2080 {
            assert_eq!(n[5], if n[2] == 36 { "left" } else { "right" }, "{n}");
        }
    }
}

#[test]
fn a_swung_arpeggio_keeps_its_hand_in_the_lower_register() {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for (i, p) in [29, 33, 36, 38, 41, 38].into_iter().enumerate() {
        let t = i as u64 * 255;
        left.push((t, t + if p == 41 { 165 } else { 255 }, p));
        let [a, b] = [[45, 48], [53, 45], [48, 53]][i % 3];
        right.extend([(t, t + 165, a), (t + 165, t + 255, b)]);
    }
    check_phrase(500, &left, &right);
}
