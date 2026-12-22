use super::Frame;

// Block-style glyphs from the lower-resolution display.
const DIGITS: [[u8; 7]; 10] = [
    [14, 17, 17, 17, 17, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [30, 1, 1, 14, 1, 1, 30],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 16, 30, 1, 1, 30],
    [14, 16, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 1, 14],
];

// Normalized stroke masks measured from the piano's 8-pixel numerals.
// Preserve all eight rows: the centre strokes distinguish 3, 5, 8 and 9.
const PIANO: [[u8; 8]; 10] = [
    [56, 76, 198, 198, 198, 100, 100, 56],
    [24, 56, 24, 24, 24, 24, 24, 126],
    [124, 198, 14, 12, 60, 96, 224, 254],
    [126, 12, 24, 60, 4, 6, 198, 124],
    [28, 60, 108, 76, 204, 254, 12, 12],
    [252, 192, 252, 6, 6, 6, 198, 124],
    [60, 96, 192, 252, 198, 198, 198, 124],
    [254, 198, 12, 24, 16, 48, 48, 48],
    [120, 196, 228, 96, 24, 158, 134, 124],
    [124, 198, 198, 126, 6, 12, 12, 120],
];

fn digit(samples: [f32; 64]) -> Option<i8> {
    let mean = samples.iter().sum::<f32>() / 64.;
    let centred = samples.map(|v| v - mean);
    let energy = centred.iter().map(|v| v * v).sum::<f32>();
    if energy < 0.6 {
        return None;
    }
    let mut scores = [0f32; 10];
    for (n, rows) in PIANO.iter().enumerate() {
        for block in [false, true] {
            let mut ink = 0.;
            let mut count = 0.;
            for (i, &v) in centred.iter().enumerate() {
                let lit = if block {
                    let x = [0, 0, 1, 2, 2, 3, 4, 4][i % 8];
                    DIGITS[n][(i / 8 * 6 + 3) / 7] & (16 >> x) != 0
                } else {
                    rows[i / 8] & (128 >> (i % 8)) != 0
                };
                if lit {
                    ink += v;
                    count += 1.;
                }
            }
            let score = ink / (energy * count * (1. - count / 64.)).sqrt();
            scores[n] = scores[n].max(score);
        }
    }
    let (index, &best) = scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    (best > 0.51
        && scores
            .iter()
            .enumerate()
            .all(|(i, &s)| i == index || best - s > 0.055))
    .then_some(index as i8)
}

impl Frame {
    fn blue(&self, x: usize, y: usize) -> bool {
        let i = (y * self.rect.w + x) * 4;
        let [b, g, r] = [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]];
        b > 135 && b.saturating_sub(g) > 28 && g.saturating_sub(r) > 48
    }
    fn ink(&self, x: usize, y: usize) -> u8 {
        let i = (y * self.rect.w + x) * 4;
        let [b, g, r] = [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]];
        if b > 165 && g > 155 {
            r.saturating_sub(55)
        } else {
            0
        }
    }
    pub(super) fn locate(&self) -> Option<([f64; 4], i8)> {
        let (width, height) = (self.rect.w, self.rect.h);
        let mut found = None;
        let mut last = None;
        // Keep the same scanlines when the second read is cropped.
        for y in ((4 - self.rect.y % 4) % 4..height).step_by(4) {
            let mut x = 0;
            while x < width {
                if !self.blue(x, y) {
                    x += 1;
                    continue;
                }
                let left = x;
                while x < width && self.blue(x, y) {
                    x += 1;
                }
                let w = x - left;
                if !(75..=1200).contains(&w) {
                    continue;
                }
                let edge = left + w / 12;
                let mut top = y;
                let mut end = y + 1;
                while top > 0 && y - top < w && self.blue(edge, top - 1) {
                    top -= 1;
                }
                while end < height && end - y < w && self.blue(edge, end) {
                    end += 1;
                }
                let h = end - top;
                if h < 44
                    || y - top < h / 7
                    || end - y < h / 7
                    || !(1.55..=2.25).contains(&(w as f64 / h as f64))
                {
                    continue;
                }
                if last == Some((left, top, w, h)) {
                    continue;
                }
                last = Some((left, top, w, h));
                let Some(value) = self.panel(left, top, w, h) else {
                    continue;
                };
                let area = self.rect.relative(left, top, w, h);
                if let Some((other, n)) = found {
                    if n != value || !same_area(other, area) {
                        return None;
                    }
                }
                found = Some((area, value));
            }
        }
        found
    }
    fn panel(&self, left: usize, top: usize, w: usize, h: usize) -> Option<i8> {
        let center = left + w / 2;
        // Check the centered Transposition, Volume and percentage rows before
        // interpreting the much shorter numeric line between the labels.
        for (start, end, min, max) in [(12, 30, 62, 89), (53, 71, 26, 46), (74, 93, 10, 32)] {
            let mut xs = (left..left + w).filter(|&x| {
                (top + h * start / 100..top + h * end / 100).any(|y| self.ink(x, y) > 65)
            });
            let a = xs.next()?;
            let b = xs.next_back()?;
            if !(min..=max).contains(&((b - a + 1) * 100 / w))
                || ((a + b) / 2).abs_diff(center) > w / 20
            {
                return None;
            }
        }
        let pitch = w as f32 / 17.;
        let rows = top + h * 31 / 100..top + h * 50 / 100;
        let cols = left + w / 3..left + w - w / 3;
        let mut x0 = left + w;
        let mut x1 = 0;
        let mut y0 = top + h;
        let mut y1 = 0;
        let mut peak = 0;
        for y in rows {
            for x in cols.clone() {
                let v = self.ink(x, y);
                peak = peak.max(v);
                if v > 39 {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                }
                if v > 65 {
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        if peak < 90 || y1 < y0 || y1 - y0 + 1 < 5 || (x0 + x1).abs_diff(center * 2) > w / 24 {
            return None;
        }
        let count = (((x1 - x0 + 1) as f32 / pitch) + 0.22).round() as usize;
        if !(1..=3).contains(&count) {
            return None;
        }
        let start = left as f32 + (w as f32 - count as f32 * pitch - 1.) / 2.;
        let mut sign = 1;
        let mut value = 0i8;
        let mut digits = 0;
        for cell in 0..count {
            let mut samples = [0.; 64];
            let mut high = 0f32;
            for (i, s) in samples.iter_mut().enumerate() {
                let x = start + pitch * (cell as f32 + ((i % 8) as f32 + 0.5) / 8.);
                let y = y0 as f32 + (y1 - y0) as f32 * (i / 8) as f32 / 7.;
                let row = |r| {
                    self.ink(x as usize, r) as f32 * (1. - x.fract())
                        + self.ink(x as usize + 1, r) as f32 * x.fract()
                };
                *s = row(y as usize) * (1. - y.fract()) + row(y as usize + 1) * y.fract();
                high = high.max(*s);
            }
            if high < 38. {
                return None;
            }
            for s in &mut samples {
                *s /= high;
            }
            // The minus can occupy a single scanline between two sample rows.
            let bar = samples[16..48]
                .as_chunks::<8>()
                .0
                .iter()
                .any(|line| line.iter().filter(|&&v| v > 0.5).count() >= 4);
            let corners = [0, 1, 2, 5, 6, 7, 56, 57, 58, 61, 62, 63]
                .iter()
                .all(|&i| samples[i] < 0.48);
            if cell == 0 && count > 1 && bar && corners {
                let stem = [0, 1, 6, 7]
                    .iter()
                    .filter(|&&row| samples[row * 8 + 3].max(samples[row * 8 + 4]) > 0.5)
                    .count();
                sign = match stem {
                    0 => -1,
                    3 | 4 => 1,
                    _ => return None,
                };
                continue;
            }
            if digits == 2 || high < 85. {
                return None;
            }
            let n = digit(samples)?;
            if n == 0 && digits == 0 && count > 1 {
                return None;
            }
            value = value * 10 + n;
            digits += 1;
        }
        (value <= 50).then_some(sign * value)
    }
}
pub(super) fn same_area(a: [f64; 4], b: [f64; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < a[2 + i % 2] * 0.07)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detection::Rect;

    fn panel(text: &str, scale: usize) -> Frame {
        let (w, h) = (134 * scale, 70 * scale);
        let mut frame = Frame::new(
            Rect::new(w, h, None).unwrap(),
            [246, 145, 45, 255].repeat(w * h),
        )
        .unwrap();
        let mut dot = |x: usize, y: usize| {
            for row in y * scale..(y + 1) * scale {
                for col in x * scale..(x + 1) * scale {
                    let i = (row * w + col) * 4;
                    frame.pixels[i..i + 3].fill(240);
                }
            }
        };
        for (y, width) in [(16, 100), (44, 44), (58, 30)] {
            for x in 67 - width / 2..67 + width / 2 {
                dot(x, y);
            }
        }
        for (i, ch) in text.bytes().enumerate() {
            let rows = match ch {
                b'-' => [0, 0, 0, 31, 0, 0, 0],
                b'+' => [4, 4, 4, 31, 4, 4, 4],
                _ => DIGITS[(ch - b'0') as usize],
            };
            for (y, bits) in rows.iter().enumerate() {
                for x in 0..8 {
                    let col = [0, 0, 1, 2, 2, 3, 4, 4][x];
                    if bits & (16 >> col) != 0 {
                        dot(67 - text.len() * 4 + i * 8 + x, 26 + y);
                    }
                }
            }
        }
        frame
    }

    #[cfg(windows)]
    #[test]
    fn only_a_visible_panel_can_skip_window_capture() {
        let mut frame = panel("-9", 1);
        frame.rect.x = 320;
        frame.rect.y = 440;
        frame.rect.width = 1920;
        frame.rect.height = 1080;
        use crate::detection::windows::visible_panel;
        assert!(visible_panel(&frame, |rect| rect.x < 300 || rect.y < 420));
        assert!(!visible_panel(&frame, |_| true));
        frame.pixels.fill(0);
        assert!(!visible_panel(&frame, |_| false));
    }

    #[test]
    fn all_piano_numerals_are_distinct() {
        for (n, mask) in PIANO.iter().enumerate() {
            let coverage = std::array::from_fn(|i| {
                if mask[i / 8] & (128 >> (i % 8)) != 0 {
                    0.95
                } else {
                    0.1
                }
            });
            assert_eq!(digit(coverage), Some(n as i8));
        }
        assert_eq!(digit([0.5; 64]), None);
        assert!(panel("-0", 1).locate().is_none());
    }

    #[test]
    fn thin_minus_with_even_height_digit() {
        let mut frame = panel("-4", 1);
        // Eight-pixel text with a one-pixel minus just above the midpoint.
        let stride = frame.rect.w * 4;
        frame
            .pixels
            .copy_within(32 * stride..33 * stride, 33 * stride);
        for shift in 0..4 {
            let y = shift * stride;
            let mut source = frame.pixels.clone();
            source.rotate_right(y);
            let mut rect = frame.rect;
            rect.y = 4 - shift;
            rect.height += 4;
            let sample = Frame::new(rect, source).unwrap();
            assert_eq!(sample.locate().map(|(_, v)| v), Some(-4));
        }
    }
    #[test]
    fn preview_suggests_only_readable_panels() {
        let preview = panel("-4", 1).preview().unwrap();
        assert_eq!(preview.found, Some(([0., 0., 1., 1.], -4)));
        assert_eq!((preview.width, preview.height), (134, 70));
        assert!(preview.image.starts_with("data:image/png;base64,"));
        assert!(panel("", 1).preview().unwrap().found.is_none());
    }

    #[test]
    fn signed_values_and_invalid_panels() {
        for scale in [1, 2, 3] {
            for n in -50..=50 {
                let text = n.to_string();
                assert_eq!(
                    panel(&text, scale).locate().map(|(_, v)| v),
                    Some(n),
                    "{n} at {scale}x"
                );
            }
        }
        assert_eq!(panel("+2", 1).locate().unwrap().1, 2);
        for text in ["", "-", "51", "-99", "100"] {
            assert!(panel(text, 1).locate().is_none());
        }
        let mut missing = panel("4", 1);
        missing.pixels[134 * 4 * 40..].fill(0);
        assert!(missing.locate().is_none());
    }
}
