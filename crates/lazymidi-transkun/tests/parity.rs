use lazymidi_core::smf::{EventKind, Smf};
use lazymidi_transkun::{probe, Transcriber};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn path(key: &str) -> PathBuf {
    std::env::var_os(key)
        .unwrap_or_else(|| panic!("Set {key} to the reference fixture or native runtime path."))
        .into()
}

// PyTorch writes at 120 bpm but reference files can use different PPQ.
fn messages(bytes: &[u8]) -> BTreeMap<(u8, u8, u8), Vec<f64>> {
    let midi = Smf::parse(bytes).unwrap();
    let mut messages = BTreeMap::<_, Vec<_>>::new();
    for e in midi.tracks.into_iter().flatten() {
        if let EventKind::Channel { status, data } = e.kind {
            let (kind, val) = match status >> 4 {
                8 => (9, 0),
                9 | 11 => (status >> 4, data[1]),
                _ => continue,
            };
            messages
                .entry((kind, data[0], val))
                .or_default()
                .push(e.tick as f64 * 0.5 / f64::from(midi.division));
        }
    }
    for times in messages.values_mut() {
        times.sort_by(f64::total_cmp);
    }
    messages
}

#[test]
#[ignore = "requires a native ORT library, model weights, 44.1 kHz float WAV and the original PyTorch reference MIDI"]
fn transcribes_like_pytorch() {
    let ort = path("LAZYMIDI_TEST_ORT");
    let model = path("LAZYMIDI_TEST_TRANSKUN_MODEL");
    let device = std::env::var("LAZYMIDI_TEST_TRANSKUN_DEVICE").unwrap_or_else(|_| "cpu".into());
    let load = Instant::now();
    let mut engine = Transcriber::new(&ort, &model, &device).unwrap();
    eprintln!("Model load {device}: {:?}", load.elapsed());
    let started = Instant::now();
    let result = engine
        .transcribe(&path("LAZYMIDI_TEST_TRANSKUN_WAV"), &AtomicBool::new(false))
        .unwrap();
    eprintln!("Transcription {device}: {:?}", started.elapsed());
    let emitted = messages(&result);
    if let Some(output) = std::env::var_os("LAZYMIDI_TEST_TRANSKUN_OUTPUT") {
        std::fs::write(output, result).unwrap();
    }
    let original = messages(&std::fs::read(path("LAZYMIDI_TEST_TRANSKUN_MIDI")).unwrap());
    assert_eq!(
        emitted.keys().collect::<Vec<_>>(),
        original.keys().collect::<Vec<_>>(),
        "note, velocity or pedal discrepancy"
    );
    let mut error = 0.0_f64;
    for (kind, times) in emitted {
        assert_eq!(
            times.len(),
            original[&kind].len(),
            "different number of {kind:?} events"
        );
        for (a, b) in times.iter().zip(&original[&kind]) {
            error = error.max((a - b).abs());
        }
    }
    eprintln!("Maximum note or pedal timestamp error: {error:.6} s");
    assert!(error <= 0.025);
}

#[test]
#[ignore = "requires the target provider's native library and Transkun model weights"]
fn qualifies_native_provider() {
    probe(
        &path("LAZYMIDI_TEST_ORT"),
        &path("LAZYMIDI_TEST_TRANSKUN_MODEL"),
        &std::env::var("LAZYMIDI_TEST_TRANSKUN_DEVICE").unwrap_or_else(|_| "cpu".into()),
    )
    .unwrap();
}
