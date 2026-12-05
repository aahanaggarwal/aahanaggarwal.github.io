use wasm_bindgen::prelude::*;

const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

#[inline]
fn luma(r: u8, g: u8, b: u8) -> f32 {
    0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32)
}

/// Real-time Floyd-Steinberg 1-bit phosphor green dither directly on an RGBA buffer.
#[wasm_bindgen]
pub fn render_dither(rgba: &mut [u8], w: usize, h: usize, threshold: u8) {
    if rgba.len() < w * h * 4 || w == 0 || h == 0 {
        return;
    }
    let mut err = vec![0.0f32; w * h];
    for i in 0..(w * h) {
        let o = i * 4;
        err[i] = luma(rgba[o], rgba[o + 1], rgba[o + 2]);
    }
    let t = threshold as f32;

    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let old = err[idx];
            let on = old >= t;
            let new_val = if on { 255.0 } else { 0.0 };
            let quant = old - new_val;

            let o = idx * 4;
            if on {
                rgba[o] = 28;
                rgba[o + 1] = 255;
                rgba[o + 2] = 92;
                rgba[o + 3] = 255;
            } else {
                rgba[o] = 5;
                rgba[o + 1] = 8;
                rgba[o + 2] = 6;
                rgba[o + 3] = 255;
            }

            if x + 1 < w {
                err[idx + 1] += quant * (7.0 / 16.0);
            }
            if y + 1 < h {
                if x > 0 {
                    err[idx + w - 1] += quant * (3.0 / 16.0);
                }
                err[idx + w] += quant * (5.0 / 16.0);
                if x + 1 < w {
                    err[idx + w + 1] += quant * (1.0 / 16.0);
                }
            }
        }
    }
}

/// Real-time Sobel neon contour edge detection directly on an RGBA buffer.
#[wasm_bindgen]
pub fn render_edges(rgba: &mut [u8], w: usize, h: usize, gain: u8) {
    if rgba.len() < w * h * 4 || w < 3 || h < 3 {
        return;
    }
    let mut gray = vec![0.0f32; w * h];
    for i in 0..(w * h) {
        let o = i * 4;
        gray[i] = luma(rgba[o], rgba[o + 1], rgba[o + 2]);
    }
    let scale = (gain as f32 / 80.0).clamp(0.4, 3.0);

    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                rgba[o] = 5;
                rgba[o + 1] = 8;
                rgba[o + 2] = 6;
                rgba[o + 3] = 255;
                continue;
            }
            let tl = gray[(y - 1) * w + (x - 1)];
            let tc = gray[(y - 1) * w + x];
            let tr = gray[(y - 1) * w + (x + 1)];
            let ml = gray[y * w + (x - 1)];
            let mr = gray[y * w + (x + 1)];
            let bl = gray[(y + 1) * w + (x - 1)];
            let bc = gray[(y + 1) * w + x];
            let br = gray[(y + 1) * w + (x + 1)];

            let gx = -tl + tr - 2.0 * ml + 2.0 * mr - bl + br;
            let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
            let mag = ((gx * gx + gy * gy).sqrt() * scale).clamp(0.0, 255.0);

            if mag < 28.0 {
                rgba[o] = 5;
                rgba[o + 1] = 8;
                rgba[o + 2] = 6;
            } else {
                let f = mag / 255.0;
                rgba[o] = (f * 90.0) as u8;
                rgba[o + 1] = (50.0 + f * 205.0) as u8;
                rgba[o + 2] = if f > 0.72 { (f * 230.0) as u8 } else { (f * 110.0) as u8 };
            }
            rgba[o + 3] = 255;
        }
    }
}

/// Converts a downsampled RGBA frame into Matrix phosphor ASCII lines.
#[wasm_bindgen]
pub fn render_ascii(rgba: &[u8], w: usize, h: usize) -> String {
    if rgba.len() < w * h * 4 || w == 0 || h == 0 {
        return String::new();
    }
    let mut out = String::with_capacity((w + 1) * h);
    let max_idx = (ASCII_RAMP.len() - 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let lum = luma(rgba[o], rgba[o + 1], rgba[o + 2]);
            let idx = ((lum / 255.0) * max_idx).round().clamp(0.0, max_idx) as usize;
            out.push(ASCII_RAMP[idx] as char);
        }
        if y + 1 < h {
            out.push('\n');
        }
    }
    out
}

/// Converts a 2x4 subpixel RGBA frame into crisp high-resolution Unicode Braille art.
#[wasm_bindgen]
pub fn render_braille(rgba: &[u8], w: usize, h: usize, threshold: u8) -> String {
    if rgba.len() < w * h * 4 || w < 2 || h < 4 {
        return String::new();
    }
    let cols = w / 2;
    let rows = h / 4;
    let t = threshold as f32;
    let mut out = String::with_capacity((cols + 1) * rows * 3);

    // Braille dot bit mapping for (dx, dy) in 2x4 cell
    const BITS: [(usize, usize, u8); 8] = [
        (0, 0, 0x01),
        (0, 1, 0x02),
        (0, 2, 0x04),
        (1, 0, 0x08),
        (1, 1, 0x10),
        (1, 2, 0x20),
        (0, 3, 0x40),
        (1, 3, 0x80),
    ];

    for cy in 0..rows {
        for cx in 0..cols {
            let mut mask = 0u8;
            for (dx, dy, bit) in BITS {
                let px = cx * 2 + dx;
                let py = cy * 4 + dy;
                let o = (py * w + px) * 4;
                if luma(rgba[o], rgba[o + 1], rgba[o + 2]) >= t {
                    mask |= bit;
                }
            }
            let ch = char::from_u32(0x2800 + mask as u32).unwrap_or(' ');
            out.push(ch);
        }
        if cy + 1 < rows {
            out.push('\n');
        }
    }
    out
}
