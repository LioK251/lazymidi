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
