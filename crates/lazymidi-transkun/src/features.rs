use crate::{check_cancelled, Result, HOP, MELS, WINDOW, WINDOWS};
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const BINS: usize = WINDOW / 2 + 1;

fn floats(path: &Path, count: usize) -> Result<Vec<f32>> {
    let bytes = fs::read(path)?;
    if bytes.len() != count * 4 {
        return Err(format!("Unexpected size for {}.", path.display()).into());
    }
    let values: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&v| f32::from_le_bytes(v))
        .collect();
    if !values.iter().all(|x| x.is_finite()) {
        return Err("Invalid Transkun feature weights.".into());
    }
    Ok(values)
}

struct Fft {
    reversed: Vec<usize>,
    twiddles: Vec<(f32, f32)>,
}

impl Fft {
    fn new() -> Self {
        let reversed = (0..WINDOW)
            .map(|n| n.reverse_bits() >> (usize::BITS - WINDOW.ilog2()))
            .collect();
        let twiddles = (0..WINDOW / 2)
            .map(|n| {
                let angle = -std::f64::consts::TAU * n as f64 / WINDOW as f64;
                (angle.cos() as f32, angle.sin() as f32)
            })
            .collect();
        Self { reversed, twiddles }
    }

    fn powers(
        &self,
        input: &[f32],
        window: &[f32],
        mean: f32,
        gain: f32,
        buf: &mut [(f32, f32)],
        power: &mut [f32],
    ) {
        for ((point, &i), &w) in input.iter().zip(&self.reversed).zip(window) {
            buf[i] = ((point - mean) * gain * w, 0.0);
        }
        let mut width = 2;
        while width <= WINDOW {
            let half = width / 2;
            let step = WINDOW / width;
            for group in buf.chunks_exact_mut(width) {
                let (even, odd) = group.split_at_mut(half);
                for (j, (a, b)) in even.iter_mut().zip(odd).enumerate() {
                    let (wr, wi) = self.twiddles[j * step];
                    let (r, i) = (b.0 * wr - b.1 * wi, b.0 * wi + b.1 * wr);
                    *b = (a.0 - r, a.1 - i);
                    *a = (a.0 + r, a.1 + i);
                }
            }
            width *= 2;
        }
        for (sum, &(re, im)) in power.iter_mut().zip(buf.iter()) {
            *sum += (re * re + im * im) / WINDOW as f32;
        }
    }
}

pub(crate) struct FrontEnd {
    fft: Fft,
    windows: Vec<f32>,
    filters: Vec<(usize, Vec<f32>)>,
}

impl FrontEnd {
    pub fn load(dir: &Path) -> Result<Self> {
        let windows = floats(&dir.join("windows.f32"), WINDOWS * WINDOW)?;
        let matrix = floats(&dir.join("freq2mels.f32"), BINS * MELS)?;
        let filters = (0..MELS)
            .map(|band| {
                let column: Vec<_> = (0..BINS).map(|i| matrix[i * MELS + band]).collect();
                let first = column.iter().position(|&v| v != 0.0).unwrap_or(0);
                let end = column
                    .iter()
                    .rposition(|&v| v != 0.0)
                    .map_or(first, |i| i + 1);
                (first, column[first..end].to_vec())
            })
            .collect();
        Ok(Self {
            fft: Fft::new(),
            windows,
            filters,
        })
    }

    pub fn compute(&self, padded: &[Vec<f32>], cancel: &AtomicBool) -> Result<Vec<f32>> {
        let frames = (padded[0].len() - WINDOW) / HOP + 1;
        let n = (frames * WINDOW * padded.len()) as f64;
        let mut total = 0.0_f64;
        let mut squares = 0.0_f64;
        for channel in padded {
            for frame in channel.windows(WINDOW).step_by(HOP) {
                for &sample in frame {
                    let x = f64::from(sample);
                    total += x;
                    squares += x * x;
                }
            }
        }
        let mean = total / n;
        let gain = 1.0 / (((squares - total * mean).max(0.0) / (n - 1.0)).sqrt() + 1e-8);
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        let chunk_frames = frames.div_ceil(threads);
        let mut features = vec![0.0; frames * MELS * WINDOWS];
        std::thread::scope(|scope| {
            for (index, chunk) in features
                .chunks_mut(chunk_frames * MELS * WINDOWS)
                .enumerate()
            {
                scope.spawn(move || {
                    let mut buf = vec![(0.0, 0.0); WINDOW];
                    let mut power = vec![0.0; BINS];
                    let ln_epsilon = 1e-5_f32.ln();
                    for (offset, row) in chunk.chunks_mut(MELS * WINDOWS).enumerate() {
                        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            break;
                        }
                        let start = (index * chunk_frames + offset) * HOP;
                        for (w, window) in self.windows.as_chunks::<WINDOW>().0.iter().enumerate() {
                            power.fill(0.0);
                            for channel in padded {
                                self.fft.powers(
                                    &channel[start..start + WINDOW],
                                    window,
                                    mean as f32,
                                    gain as f32,
                                    &mut buf,
                                    &mut power,
                                );
                            }
                            for (m, (bin, weights)) in self.filters.iter().enumerate() {
                                let mel: f32 =
                                    power[*bin..].iter().zip(weights).map(|(p, w)| p * w).sum();
                                row[m * WINDOWS + w] = ((mel / padded.len() as f32 + 1e-5).ln()
                                    - ln_epsilon)
                                    / -ln_epsilon;
                            }
                        }
                    }
                });
            }
        });
        check_cancelled(cancel)?;
        Ok(features)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the published ref3b audio/features and front-end weights"]
    fn matches_reference_features() {
        let model =
            std::path::PathBuf::from(std::env::var_os("LAZYMIDI_TEST_TRANSKUN_MODEL").unwrap());
        let x = floats(&model.join("ref3b_audio.f32"), 66150).unwrap();
        let frames = x.len().div_ceil(HOP) + 1;
        let mut padded = vec![0.0; (frames - 1) * HOP + WINDOW];
        padded[WINDOW / 2..WINDOW / 2 + x.len()].copy_from_slice(&x);
        let predicted = FrontEnd::load(&model)
            .unwrap()
            .compute(&[padded], &AtomicBool::new(false))
            .unwrap();
        let expected = floats(&model.join("ref3b_features.f32"), frames * MELS * WINDOWS).unwrap();
        let max_error = predicted
            .iter()
            .zip(expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_error < 5e-4, "Largest mel feature error: {max_error}");
    }

    #[test]
    fn fft_preserves_a_bin_centred_sine() {
        let x: Vec<_> = (0..WINDOW)
            .map(|j| (std::f64::consts::TAU * 17.0 * j as f64 / WINDOW as f64).sin() as f32)
            .collect();
        let mut p = vec![0.0; BINS];
        Fft::new().powers(
            &x,
            &vec![1.0; WINDOW],
            0.0,
            1.0,
            &mut vec![(0.0, 0.0); WINDOW],
            &mut p,
        );
        assert!((p[17] - WINDOW as f32 / 4.0).abs() < 0.001);
        assert!(p.iter().enumerate().all(|(i, &v)| i == 17 || v < 1e-6));
    }
}
