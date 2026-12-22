mod reader;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Game;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Game;
#[cfg(target_os = "linux")]
mod linux;
use base64::Engine;
use lazymidi_core::runtime::{Command, Snapshot};
#[cfg(target_os = "linux")]
use linux::Game;
use std::{sync::Mutex, time::Duration};
use tauri::Manager;

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    width: usize,
    height: usize,
}
impl Rect {
    fn new(width: usize, height: usize, area: Option<[f64; 4]>) -> Result<Self, String> {
        if !(80..=16384).contains(&width)
            || !(48..=16384).contains(&height)
            || width * height > 36_000_000
        {
            return Err("Unsupported game window size.".into());
        }
        let [x, y, w, h] = area.unwrap_or([0., 0., 1., 1.]);
        let right = (((x + w) * width as f64).ceil() as usize).min(width);
        let bottom = (((y + h) * height as f64).ceil() as usize).min(height);
        let x = (x * width as f64) as usize;
        let y = (y * height as f64) as usize;
        if x >= right || y >= bottom {
            return Err("Select the whole blue display.".into());
        }
        Ok(Self {
            x,
            y,
            w: right - x,
            h: bottom - y,
            width,
            height,
        })
    }
    fn relative(&self, x: usize, y: usize, w: usize, h: usize) -> [f64; 4] {
        let (width, height) = (self.width as f64, self.height as f64);
        [
            (self.x + x) as f64 / width,
            (self.y + y) as f64 / height,
            w as f64 / width,
            h as f64 / height,
        ]
    }
}
#[derive(serde::Serialize)]
pub struct Preview {
    image: String,
    width: usize,
    height: usize,
    found: Option<([f64; 4], i8)>,
}

struct Frame {
    rect: Rect,
    pixels: Vec<u8>,
}
impl Frame {
    fn new(rect: Rect, pixels: Vec<u8>) -> Result<Self, String> {
        if pixels.len() != rect.w * rect.h * 4 {
            return Err("Unable to capture the display.".into());
        }
        Ok(Self { rect, pixels })
    }
    fn preview(self) -> Result<Preview, String> {
        let mut png = Vec::new();
        let scale = self.rect.w.div_ceil(1920).max(self.rect.h.div_ceil(1200));
        let mut rgb = Vec::new();
        for row in self.pixels.chunks_exact(self.rect.w * 4).step_by(scale) {
            for px in row.as_chunks::<4>().0.iter().step_by(scale) {
                rgb.extend_from_slice(&[px[2], px[1], px[0]]);
            }
        }
        let mut encoder = png::Encoder::new(
            &mut png,
            self.rect.w.div_ceil(scale) as u32,
            self.rect.h.div_ceil(scale) as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .map_err(|e| e.to_string())?
            .write_image_data(&rgb)
            .map_err(|e| e.to_string())?;
        Ok(Preview {
            image: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            ),
            width: self.rect.w,
            height: self.rect.h,
            found: self.locate(),
        })
    }
}

fn choose<T>(mut games: Vec<T>) -> Result<T, String> {
    match games.len() {
        0 => Err("Roblox is not open.".into()),
        1 => Ok(games.remove(0)),
        _ => Err("Select one Roblox window.".into()),
    }
}

fn wait_for(ready: impl Fn() -> bool, active: impl Fn() -> bool) -> Result<(), String> {
    for _ in 0..40 {
        if ready() {
            return Ok(());
        }
        if !active() {
            return Err("Cancelled.".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("Roblox unavailable.".into())
}

fn acquire(active: impl Fn() -> bool) -> Result<Game, String> {
    let game = Game::find()?;
    if !game.focused() {
        if !active() {
            return Err("Cancelled.".into());
        }
        game.activate(&active)?;
        #[cfg(not(windows))]
        std::thread::sleep(Duration::from_millis(40));
    }
    if !active() || !game.focused() {
        return Err("Focus changed.".into());
    }
    Ok(game)
}

#[tauri::command]
pub async fn transpose_preview(window: tauri::WebviewWindow) -> Result<Preview, String> {
    if window.label() != "main" {
        return Err("Open Settings first.".into());
    }
    // Picking an area never sends keys or changes the active window.
    tauri::async_runtime::spawn_blocking(|| Game::find()?.capture(None)?.preview())
        .await
        .map_err(|e| e.to_string())?
}

static LAST_READING: Mutex<Option<Reading>> = Mutex::new(None);

// Include the panel edges even if the picker rounded to a nearby preview pixel.
fn padded([x, y, w, h]: [f64; 4]) -> [f64; 4] {
    let left = (x - w * 0.06).max(0.);
    let top = (y - h * 0.06).max(0.);
    [
        left,
        top,
        (x + w * 1.06).min(1.) - left,
        (y + h * 1.06).min(1.) - top,
    ]
}
type Reading = ([f64; 4], i8);

fn stable_read(
    manual: Option<[f64; 4]>,
    cached: Option<Reading>,
    verifying: Option<i8>,
    mut sample: impl FnMut(Option<[f64; 4]>, u64) -> Result<Option<Reading>, String>,
) -> Result<Reading, String> {
    let mut previous: Option<Reading> = None;
    // Reuse the exact panel inside a larger manual selection. Fall back to the selection if it moves.
    let mut region = cached
        .map(|(area, _)| area)
        .filter(|a| {
            manual
                .is_none_or(|m| (0..2).all(|i| a[i] >= m[i] && a[i] + a[i + 2] <= m[i] + m[i + 2]))
        })
        .or(manual);
    // Retry missed frames only during this step. Require consecutive, matching values.
    for (attempt, retry) in [0, 35, 75, 150, 250, 400].into_iter().enumerate() {
        // Check the next frame promptly, but don't resend keys while the display catches up.
        let late = previous.is_some_and(|(_, n)| verifying.is_some_and(|target| target != n));
        // A fast redraw needs just one more frame. Give a mismatched value at least
        // 101 ms from release (8 + 16 + 24 + 53) before authorizing a correction.
        let delay = match previous {
            Some(_) if late => match attempt {
                1 => 16,
                2 => 24,
                _ => 53,
            },
            Some(_) if verifying.is_some() => 8,
            Some(_) => 16,
            None => retry,
        };
        let next = sample(region.map(padded), delay)?;
        // A matching fresh frame can reuse the last confirmed reading before a new step.
        // After output, always require two fresh frames.
        let prior = if attempt == 0 && verifying.is_none() {
            cached
        } else {
            previous
        };
        if let (Some((a, n)), Some((b, m))) = (prior, next) {
            if n == m && reader::same_area(a, b) && !(late && attempt < 3) {
                return Ok((b, m));
            }
        }
        previous = next;
        region = next.map(|v| v.0).or(manual);
    }
    Err("Unconfirmed transposition".into())
}

fn read(
    game: &Game,
    manual: Option<[f64; 4]>,
    verifying: Option<i8>,
    active: impl Fn() -> bool,
) -> Result<i8, String> {
    let cached = *LAST_READING
        .lock()
        .map_err(|_| "Display area unavailable.")?;
    let (area, value) = stable_read(manual, cached, verifying, |region, delay| {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        if !active() || !game.focused() {
            return Err("Cancelled.".into());
        }
        #[cfg(windows)]
        let frame = game.sample(region);
        #[cfg(not(windows))]
        let frame = game.capture(region);
        Ok(frame.ok().and_then(|frame| frame.locate()))
    })?;
    *LAST_READING
        .lock()
        .map_err(|_| "Display area unavailable.")? = Some((area, value));
    Ok(value)
}

pub fn start(app: tauri::AppHandle, snapshot: &Snapshot) {
    let job = snapshot.transpose.job;
    let verifying = (snapshot.transpose.checks > 0).then(|| snapshot.transpose.expected());
    let area = snapshot.settings.transpose_area;
    let sheet = app
        .state::<crate::commands::App>()
        .sheet_generation
        .load(std::sync::atomic::Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<crate::commands::App>();
        let active = || {
            let status = state.runtime.snapshot().transpose;
            status.detecting && status.job == job && crate::shortcuts::monitor_visible(&app)
        };
        if !active() {
            return;
        }
        let game = if verifying.is_some() {
            // Give Roblox time to redraw. Never reclaim focus during a correction.
            std::thread::sleep(Duration::from_millis(8));
            Game::find().and_then(|game| {
                if game.focused() && active() {
                    Ok(game)
                } else {
                    Err("Cancelled.".into())
                }
            })
        } else {
            acquire(active)
        };
        let reading = game
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|game| read(game, area, verifying, active));
        if active() {
            let reading = reading.and_then(|n| {
                if sheet
                    != state
                        .sheet_generation
                        .load(std::sync::atomic::Ordering::SeqCst)
                {
                    return Err("Sheet changed.".into());
                }
                if !game?.focused() {
                    return Err("Game lost focus.".into());
                }
                Ok(n)
            });
            let _ = state.runtime.command(Command::Detected { job, reading });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovers_from_transient_frames_and_never_sends_an_uncertain_reading() {
        let area = [0.1, 0.2, 0.2, 0.1];
        let mut frames = [None, Some(-4), Some(-5), None, Some(-5), Some(-5)].into_iter();
        assert_eq!(
            stable_read(Some(area), None, None, |r, _| {
                assert_eq!(r, Some(padded(area)));
                Ok(frames.next().unwrap().map(|n| (area, n)))
            })
            .unwrap(),
            (area, -5)
        );
        let mut calls = 0;
        assert!(stable_read(None, Some((area, -4)), None, |r, _| {
            if calls > 0 {
                assert_eq!(r, None);
            }
            calls += 1;
            Ok(None)
        })
        .is_err());
        assert_eq!(calls, 6);
        assert!(stable_read(None, None, None, |_, _| Err("Cancelled.".into())).is_err());
    }
    #[test]
    fn cached_crop_stays_inside_the_selected_search_area_or_falls_back() {
        let manual = [0.1, 0.2, 0.6, 0.4];
        let panel = [0.2, 0.3, 0.2, 0.1];
        for (area, first) in [(panel, panel), ([0.8, 0.1, 0.1, 0.1], manual)] {
            let mut regions = Vec::new();
            let result = stable_read(Some(manual), Some((area, 3)), None, |region, _| {
                regions.push(region.unwrap());
                Ok((regions.len() > 1).then_some((panel, -3)))
            });
            assert_eq!(result, Ok((panel, -3)));
            assert_eq!(regions, vec![padded(first), padded(manual), padded(panel)]);
        }
    }

    #[test]
    fn fast_step_still_requires_a_fresh_matching_display() {
        let area = [0.1, 0.2, 0.2, 0.1];
        for (value, waits) in [(-9, vec![0]), (9, vec![0, 16])] {
            let mut delays = Vec::new();
            let reading = stable_read(Some(area), Some((area, -9)), None, |_, delay| {
                delays.push(delay);
                Ok(Some((area, value)))
            });
            assert_eq!(reading, Ok((area, value)));
            assert_eq!(delays, waits);
        }
    }

    #[test]
    fn confirms_a_signed_target_quickly_but_waits_for_late_presses() {
        let area = [0.1, 0.2, 0.2, 0.1];
        for (frames, waits) in [
            (vec![-3, -3], vec![0, 8]),
            (vec![3, -3, -3], vec![0, 16, 8]),
            (vec![3, 3, -3, -3], vec![0, 16, 24, 8]),
            (vec![3, 3, 3, 3], vec![0, 16, 24, 53]),
        ] {
            let expected = *frames.last().unwrap();
            let mut frames = frames.into_iter();
            let mut delays = Vec::new();
            let reading = stable_read(None, Some((area, -3)), Some(-3), |_, delay| {
                delays.push(delay);
                Ok(frames.next().map(|n| (area, n)))
            });
            assert_eq!(reading, Ok((area, expected)));
            assert_eq!(delays, waits);
        }
    }

    #[test]
    fn capture_padding_stays_inside_window() {
        assert_eq!(padded([0., 0., 1., 1.]), [0., 0., 1., 1.]);
        let [x, y, w, h] = padded([0.2, 0.3, 0.1, 0.1]);
        assert!(x < 0.2 && y < 0.3 && x + w > 0.30 && y + h > 0.40);
    }
    #[test]
    fn focus_selection_requires_one_target_and_stops_on_cancel() {
        assert!(choose(Vec::<u32>::new()).is_err());
        assert!(choose(vec![1, 2]).is_err());
        assert_eq!(choose(vec![4]).unwrap(), 4);
        assert!(wait_for(|| false, || false).is_err());
        assert!(wait_for(|| true, || true).is_ok());
    }
    #[test]
    #[ignore = "User-supplied display fixture"]
    fn reference_display() {
        let file = std::fs::File::open(std::env::var_os("LAZYMIDI_PANEL").unwrap()).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        for p in data.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        let rect = Rect::new(info.width as usize, info.height as usize, None).unwrap();
        let frame = Frame::new(rect, data).unwrap();
        let (area, n) = frame.locate().unwrap();
        let expected = std::env::var("LAZYMIDI_EXPECTED").map_or(-4, |s| s.parse::<i8>().unwrap());
        assert_eq!(n, expected);
        let crop = Rect::new(rect.w, rect.h, Some(area)).unwrap();
        let mut data = Vec::new();
        for row in frame
            .pixels
            .chunks_exact(rect.w * 4)
            .skip(crop.y)
            .take(crop.h)
        {
            data.extend_from_slice(&row[crop.x * 4..(crop.x + crop.w) * 4]);
        }
        let cached = Frame::new(crop, data).unwrap();
        assert_eq!(cached.locate().unwrap().1, expected);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            assert_eq!(std::hint::black_box(&cached).locate().unwrap().1, expected);
        }
        println!("100 cached reads: {:?}", start.elapsed());
        let preview = frame.preview().unwrap();
        assert_eq!(preview.found, Some((area, expected)));
        assert_eq!((preview.width, preview.height), (rect.w, rect.h));
    }
}
