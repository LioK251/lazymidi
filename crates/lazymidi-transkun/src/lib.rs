//! Local piano transcription using the Transkun 2.0.1 ONNX export.

mod decode;
mod features;
mod wav;
pub mod worker;

use decode::Stitcher;
use features::FrontEnd;
use ort::{ep, session::Session, value::Tensor};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const RATE: usize = 44_100;
const WINDOW: usize = 4096;
const HOP: usize = 1024;
const MELS: usize = 229;
const WINDOWS: usize = 6;
const TRACKS: usize = 90;
const CONTEXT: usize = 256;
const SEGMENT: usize = 16 * RATE;
const PADDING: usize = 8 * RATE;
const STEP: usize = PADDING.div_ceil(HOP) * HOP;
const FRAMES: usize = SEGMENT.div_ceil(HOP) + 1;
const PADDED: usize = (FRAMES - 1) * HOP + WINDOW;
static LOADED: Mutex<Option<PathBuf>> = Mutex::new(None);

fn check_cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled by user.".into());
    }
    Ok(())
}

fn load_library(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err("Choose an absolute ONNX Runtime library path.".into());
    }
    let path = path.canonicalize()?;
    let mut loaded = LOADED
        .lock()
        .map_err(|_| "Could not initialize ONNX Runtime.")?;
    if let Some(old) = loaded.as_ref() {
        if old != &path {
            return Err("Switch ONNX Runtime libraries in a fresh transcription worker.".into());
        }
    } else {
        // Reject a bad runtime before ort can recursively initialize its API on a loader error.
        #[cfg(target_os = "macos")]
        let _runtime = {
            use sha2::{Digest, Sha256};
            let expected = if cfg!(target_arch = "aarch64") {
                "299e5a2c6ea00531ecd6bf3217e23798c1fcba1698bb386d313c8e16d7317d60"
            } else {
                "8c9c78de65ea3786f987c0d980e9c1b13a3a5fbc6b3e2965ba05b450e6e4c054"
            };
            let mut hash = Sha256::new();
            std::io::copy(&mut fs::File::open(&path)?, &mut hash)?;
            if format!("{:x}", hash.finalize()) != expected {
                return Err("ONNX Runtime checksum mismatch. Run audio setup again.".into());
            }
            // SAFETY: Only the pinned Microsoft runtime for this architecture can reach dlopen.
            unsafe { libloading::Library::new(&path) }
                .map_err(|e| format!("macOS could not load ONNX Runtime: {e}"))?
        };
        ort::init_from(&path)?
            .with_name("LazyMIDI Transkun")
            .commit();
        *loaded = Some(path);
    }
    Ok(())
}

fn session(file: &Path, device: &str, profile: Option<&Path>) -> Result<Session> {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    let mut builder = Session::builder()?
        .with_intra_threads(threads)
        .map_err(|e| e.to_string())?;
    let ep = match device {
        "cpu" => ep::CPU::default().build(),
        "cuda" if cfg!(any(target_os = "linux", windows)) => {
            ep::CUDA::default().with_tf32(false).build()
        }
        "coreml" | "mps" if cfg!(target_os = "macos") => ep::CoreML::default()
            .with_low_precision_accumulation_on_gpu(false)
            .build(),
        _ => return Err(format!("Unsupported Transkun execution provider: {device}").into()),
    };
    builder = builder
        .with_execution_providers([ep.error_on_failure()])
        .map_err(|e| e.to_string())?;
    if let Some(prefix) = profile {
        builder = builder.with_profiling(prefix).map_err(|e| e.to_string())?;
    }
    Ok(builder.commit_from_file(file)?)
}

fn array<'a>(
    outputs: &'a ort::session::SessionOutputs<'_>,
    name: &str,
    expected: &[usize],
) -> Result<&'a [f32]> {
    let (dims, values) = outputs
        .get(name)
        .ok_or_else(|| format!("Missing Transkun output {name}."))?
        .try_extract_tensor::<f32>()?;
    if !dims.iter().copied().eq(expected.iter().map(|&x| x as i64)) {
        return Err(format!("Invalid shape for Transkun output {name}: {dims:?}").into());
    }
    Ok(values)
}

/// One pair of model sessions, reusable on the same worker thread for multiple songs.
pub struct Transcriber {
    model: Session,
    heads: Session,
    frontend: FrontEnd,
    symbols: [i32; TRACKS],
}

impl Transcriber {
    pub fn new(
        runtime_library: &Path,
        model_dir: &Path,
        device: &str,
    ) -> std::result::Result<Self, String> {
        Self::load(runtime_library, model_dir, device, None).map_err(|e| e.to_string())
    }

    fn load(library: &Path, dir: &Path, device: &str, profile: Option<&Path>) -> Result<Self> {
        load_library(library)?;
        let params: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("params.json"))?)?;
        for (key, value) in [
            ("fs", RATE),
            ("windowSize", WINDOW),
            ("hopSize", HOP),
            ("nMels", MELS),
            ("nWindows", WINDOWS),
            ("rfftBins", WINDOW / 2 + 1),
            ("nSymbols", TRACKS),
            ("segmentSizeSeconds", 16),
            ("segmentHopSeconds", 8),
        ] {
            if params[key].as_f64() != Some(value as f64) {
                return Err(format!("Unsupported Transkun parameter {key}.").into());
            }
        }
        if params["eps"].as_f64() != Some(1e-5) {
            return Err("Unsupported Transkun feature normalization.".into());
        }
        let raw = fs::read(dir.join("symbols.i32"))?;
        if raw.len() != TRACKS * 4 {
            return Err("Invalid Transkun pitch map.".into());
        }
        let symbols =
            std::array::from_fn(|k| i32::from_le_bytes(raw[k * 4..k * 4 + 4].try_into().unwrap()));
        if symbols
            .as_slice()
            .iter()
            .copied()
            .ne([-64, -67].into_iter().chain(21..=108))
        {
            return Err("Unsupported Transkun pitch map.".into());
        }
        Ok(Self {
            model: session(&dir.join("transkun.onnx"), device, profile)?,
            heads: session(&dir.join("transkun-heads.onnx"), device, None)?,
            frontend: FrontEnd::load(dir)?,
            symbols,
        })
    }

    pub fn transcribe(
        &mut self,
        wav_path: &Path,
        cancel: &AtomicBool,
    ) -> std::result::Result<Vec<u8>, String> {
        self.transcribe_wav(wav_path, cancel)
            .map_err(|e| e.to_string())
    }

    fn transcribe_wav(&mut self, path: &Path, cancel: &AtomicBool) -> Result<Vec<u8>> {
        check_cancelled(cancel)?;
        let mut wav = wav::Wav::open(path)?;
        let mut padded = vec![vec![0.0; PADDED]; wav.channels];
        let mut stitch = Stitcher::new();
        for begin in (0..wav.frames + 2 * PADDING as u64).step_by(STEP) {
            check_cancelled(cancel)?;
            wav.segment(begin, &mut padded, WINDOW / 2)?;
            self.segment(
                &mut stitch,
                &padded,
                begin as f64 / RATE as f64 - 8.0,
                cancel,
            )?;
        }
        Ok(stitch.finish(&self.symbols)?.0)
    }

    fn segment(
        &mut self,
        stitch: &mut Stitcher,
        padded: &[Vec<f32>],
        time: f64,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let features = self.frontend.compute(padded, cancel)?;
        let input = Tensor::from_array(([1, FRAMES, MELS, WINDOWS], features))?;
        let results = self.model.run(ort::inputs!["featuresBatch" => input])?;
        check_cancelled(cancel)?;
        let scores = array(&results, "S", &[FRAMES, FRAMES, TRACKS])?;
        let paths = decode::intervals(scores, FRAMES, &stitch.forced);
        if paths.is_empty() {
            stitch.forced.fill(0);
            return Ok(());
        }
        let ctx = array(&results, "ctx", &[TRACKS, FRAMES, CONTEXT])?;
        let mut attr = Vec::with_capacity(paths.len() * 3 * CONTEXT);
        for iv in &paths {
            let at = |frame| (iv.track * FRAMES + frame) * CONTEXT;
            let a = &ctx[at(iv.start)..at(iv.start) + CONTEXT];
            let b = &ctx[at(iv.end)..at(iv.end) + CONTEXT];
            attr.extend_from_slice(a);
            attr.extend_from_slice(b);
            attr.extend(a.iter().zip(b).map(|(x, y)| x * y));
        }
        drop(results);
        check_cancelled(cancel)?;
        let rows = paths.len();
        let input = Tensor::from_array(([rows, 3 * CONTEXT], attr))?;
        let result = self.heads.run(ort::inputs!["attr" => input])?;
        stitch.add(
            &paths,
            array(&result, "velLogits", &[rows, 128])?,
            array(&result, "ofRaw", &[rows, 4])?,
            time,
        );
        Ok(())
    }
}

/// Test actual inference. Accelerated providers must own at least one transformer kernel.
pub fn probe(
    runtime_library: &Path,
    model_dir: &Path,
    device: &str,
) -> std::result::Result<(), String> {
    let run = || -> Result<()> {
        let directory = tempfile::tempdir()?;
        let profile = directory.path().join("transkun");
        let mut engine = Transcriber::load(
            runtime_library,
            model_dir,
            device,
            (device != "cpu").then_some(profile.as_path()),
        )?;
        let mut signal = vec![0.0; PADDED];
        for (onset, frequency) in [(0.15, 261.63), (0.90, 329.63), (1.65, 392.0)] {
            let start = WINDOW / 2 + PADDING + (onset * RATE as f64) as usize;
            for (i, out) in signal[start..]
                .iter_mut()
                .take((0.65 * RATE as f64) as usize)
                .enumerate()
            {
                let t = i as f64 / RATE as f64;
                let phase = std::f64::consts::TAU * frequency * t;
                let tone =
                    0.5 * phase.sin() + 0.2 * (2.0 * phase).sin() + 0.1 * (3.0 * phase).sin();
                *out = (tone * (-4.0 * t).exp() * (t / 0.005).min(1.0)) as f32;
            }
        }
        let mut stitch = Stitcher::new();
        engine.segment(&mut stitch, &[signal], -8.0, &AtomicBool::new(false))?;
        if stitch.finish(&engine.symbols)?.1 == 0 {
            return Err("The Transkun probe detected no piano notes.".into());
        }
        if device != "cpu" {
            let file = engine.model.end_profiling()?;
            let report: Vec<serde_json::Value> = serde_json::from_reader(fs::File::open(file)?)?;
            let name = if device == "cuda" {
                "CUDAExecutionProvider"
            } else {
                "CoreMLExecutionProvider"
            };
            if !report
                .iter()
                .any(|row| row["args"]["provider"].as_str() == Some(name))
            {
                return Err(format!("No Transkun graph kernels ran on {name}.").into());
            }
        }
        Ok(())
    };
    run().map_err(|e| e.to_string())
}
