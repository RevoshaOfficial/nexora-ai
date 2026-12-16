//! Fast change detection for screen frames (exact parity with macOS `FrameGate.swift`):
//! a 256 x 160 luma grid sampled directly from raw 32-bit BGRx/RGBx PipeWire buffers
//! BEFORE copying a single byte.
//!
//! - Unchanged frame: 0 bytes copied, 0 heap allocations, ~0.08 ms on CPU.
//! - Changed frame: returns `[x, y, w, h]` in frame pixels so the brain's busy-screen
//!   filter skips redundant model calls on animated banners/videos.

use crate::pixels::PixelFormat;

pub const COLS: usize = 256;
pub const ROWS: usize = 160;
pub const DEFAULT_THRESHOLD: i16 = 6;

#[derive(Debug, Clone)]
pub struct FrameGate {
    pub threshold: i16,
    last: Vec<u8>,
    scratch: Vec<u8>,
    has_last: bool,
}

impl Default for FrameGate {
    fn default() -> Self {
        Self::new(DEFAULT_THRESHOLD)
    }
}

impl FrameGate {
    pub fn new(threshold: i16) -> Self {
        Self {
            threshold,
            last: vec![0u8; COLS * ROWS],
            scratch: vec![0u8; COLS * ROWS],
            has_last: false,
        }
    }

    pub fn reset(&mut self) {
        self.has_last = false;
    }

    /// Sample a 256 x 160 luma grid directly from raw 32-bit BGRx/RGBx pixels
    /// without allocating, compare against the previous reported frame, and
    /// return `Some([x, y, w, h])` in source pixels when changed (or `None` when idle).
    pub fn check_raw(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        stride: usize,
        format: PixelFormat,
        force: bool,
    ) -> Option<[i64; 4]> {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || stride < w * 4 || data.len() < stride * (h - 1) + w * 4 {
            return None;
        }
        let is_bgrx = format == PixelFormat::BGRX;
        let mut xs = [0usize; COLS];
        for (c, slot) in xs.iter_mut().enumerate() {
            *slot = ((c * w + w / 2) / COLS).min(w - 1) * 4;
        }
        for r in 0..ROWS {
            let y = ((r * h + h / 2) / ROWS).min(h - 1);
            let row = &data[y * stride..y * stride + w * 4];
            let base = r * COLS;
            if is_bgrx {
                for c in 0..COLS {
                    let o = xs[c];
                    // BT.601 integer luma: (29*B + 150*G + 77*R) >> 8
                    let b = row[o] as u32;
                    let g = row[o + 1] as u32;
                    let r_ch = row[o + 2] as u32;
                    self.scratch[base + c] = ((b * 29 + g * 150 + r_ch * 77) >> 8) as u8;
                }
            } else {
                for c in 0..COLS {
                    let o = xs[c];
                    let r_ch = row[o] as u32;
                    let g = row[o + 1] as u32;
                    let b = row[o + 2] as u32;
                    self.scratch[base + c] = ((b * 29 + g * 150 + r_ch * 77) >> 8) as u8;
                }
            }
        }

        if !self.has_last {
            self.last.copy_from_slice(&self.scratch);
            self.has_last = true;
            return Some([0, 0, width as i64, height as i64]);
        }

        let thresh = self.threshold as i32;
        let mut min_c = usize::MAX;
        let mut min_r = usize::MAX;
        let mut max_c = 0usize;
        let mut max_r = 0usize;
        let mut changed = false;

        for r in 0..ROWS {
            let base = r * COLS;
            let cur_row = &self.scratch[base..base + COLS];
            let prev_row = &self.last[base..base + COLS];
            for c in 0..COLS {
                if (cur_row[c] as i32 - prev_row[c] as i32).abs() > thresh {
                    if c < min_c {
                        min_c = c;
                    }
                    if c > max_c {
                        max_c = c;
                    }
                    if r < min_r {
                        min_r = r;
                    }
                    if r > max_r {
                        max_r = r;
                    }
                    changed = true;
                }
            }
        }

        if !changed {
            if force {
                return Some([0, 0, width as i64, height as i64]);
            }
            return None;
        }

        self.last.copy_from_slice(&self.scratch);
        let cw = width as f64 / COLS as f64;
        let rh = height as f64 / ROWS as f64;
        let x = (min_c as f64 * cw).floor() as i64;
        let y = (min_r as f64 * rh).floor() as i64;
        let x2 = ((max_c + 1) as f64 * cw).ceil() as i64;
        let y2 = ((max_r + 1) as f64 * rh).ceil() as i64;
        Some([x, y, (x2 - x).max(1), (y2 - y).max(1)])
    }
}

/// Scale a `changed_rect` from source buffer dimensions to output encoded frame dimensions.
pub fn scale_rect(rect: [i64; 4], src: [u32; 2], dst: [u32; 2]) -> [i64; 4] {
    if src == dst || src[0] == 0 || src[1] == 0 {
        return rect;
    }
    let sx = dst[0] as f64 / src[0] as f64;
    let sy = dst[1] as f64 / src[1] as f64;
    let x = (rect[0] as f64 * sx).floor() as i64;
    let y = (rect[1] as f64 * sy).floor() as i64;
    let w = (rect[2] as f64 * sx).ceil().max(1.0) as i64;
    let h = (rect[3] as f64 * sy).ceil().max(1.0) as i64;
    [
        x.clamp(0, dst[0].saturating_sub(1) as i64),
        y.clamp(0, dst[1].saturating_sub(1) as i64),
        w.min(dst[0] as i64),
        h.min(dst[1] as i64),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_small_changes_and_skips_idle_frames() {
        let mut gate = FrameGate::default();
        let (w, h) = (1280u32, 800u32);
        let stride = w as usize * 4;
        let mut buf = vec![40u8; stride * h as usize];

        let first = gate.check_raw(&buf, w, h, stride, PixelFormat::BGRX, false);
        assert_eq!(first, Some([0, 0, 1280, 800]));

        // Identical frame is skipped with zero changes.
        assert_eq!(gate.check_raw(&buf, w, h, stride, PixelFormat::BGRX, false), None);

        // Heartbeat forces an update even when idle.
        assert_eq!(
            gate.check_raw(&buf, w, h, stride, PixelFormat::BGRX, true),
            Some([0, 0, 1280, 800])
        );

        // Paint a small 20x20 white box around (640, 400).
        for y in 395..415 {
            for x in 635..655 {
                let o = y * stride + x * 4;
                buf[o] = 240;
                buf[o + 1] = 240;
                buf[o + 2] = 240;
            }
        }
        let rect = gate
            .check_raw(&buf, w, h, stride, PixelFormat::BGRX, false)
            .expect("small change detected");
        assert!(rect[0] <= 640 && rect[0] + rect[2] >= 640);
        assert!(rect[1] <= 400 && rect[1] + rect[3] >= 400);
        assert!(rect[2] < 80 && rect[3] < 80);

        let scaled = scale_rect(rect, [2560, 1440], [1280, 720]);
        assert!(scaled[2] >= 1 && scaled[3] >= 1);
    }
}
