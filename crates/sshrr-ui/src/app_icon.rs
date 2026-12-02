//! The app icon as pixels, at any size: the same mark as `icons::app_mark` (a prompt chevron and
//! cursor on the accent tile), drawn with signed distances and supersampling so small sizes stay
//! crisp. Used for the window icon and, through `cargo xtask icons`, for the packaged icons.

use crate::theme::TOKENS;

/// Straight (not premultiplied) RGBA pixels of the icon, `size` × `size`, row by row.
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let n = size.max(1) as usize;
    let s = n as f32;
    let bg = TOKENS.accent;
    let fg = TOKENS.on_accent;
    // Geometry in units of the icon size, matching `app_mark`: a 24-unit grid inside a 20 % margin.
    let u = 0.6 / 24.0;
    let at = |x: f32, y: f32| (0.2 + x * u, 0.2 + y * u);
    let strokes = [(at(9.0, 6.0), at(15.0, 12.0)), (at(15.0, 12.0), at(9.0, 18.0)), (at(13.0, 18.0), at(21.0, 18.0))];
    // A bolder line than the in-app mark: icons are seen small, on busy taskbars and docks.
    let half_width = (0.034 * s).max(0.9) / s;
    let radius = 0.24;

    const SUB: usize = 4;
    let mut out = vec![0u8; n * n * 4];
    for py in 0..n {
        for px in 0..n {
            let (mut tile, mut mark) = (0.0f32, 0.0f32);
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = (px as f32 + (sx as f32 + 0.5) / SUB as f32) / s;
                    let y = (py as f32 + (sy as f32 + 0.5) / SUB as f32) / s;
                    if rounded_square(x, y, radius) <= 0.0 {
                        tile += 1.0;
                        if strokes.iter().any(|&(a, b)| segment(x, y, a, b) <= half_width) {
                            mark += 1.0;
                        }
                    }
                }
            }
            let total = (SUB * SUB) as f32;
            let (alpha, t) = (tile / total, if tile > 0.0 { mark / tile } else { 0.0 });
            let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
            let i = (py * n + px) * 4;
            out[i..i + 4].copy_from_slice(&[mix(bg.r(), fg.r()), mix(bg.g(), fg.g()), mix(bg.b(), fg.b()), (alpha * 255.0).round() as u8]);
        }
    }
    out
}

/// Signed distance to the unit square with corner radius `r` (negative inside).
fn rounded_square(x: f32, y: f32, r: f32) -> f32 {
    let qx = (x - 0.5).abs() - (0.5 - r);
    let qy = (y - 0.5).abs() - (0.5 - r);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    outside + qx.max(qy).min(0.0) - r
}

/// Distance from (x, y) to the segment a–b.
fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
}

#[cfg(test)]
mod tests {
    use super::app_icon_rgba;

    fn pixel(img: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn corners_are_transparent_and_the_mark_is_lighter_than_the_tile() {
        let size = 128;
        let img = app_icon_rgba(size as u32);
        assert_eq!(img.len(), size * size * 4);
        assert_eq!(pixel(&img, size, 0, 0)[3], 0, "rounded corner");
        let tile = pixel(&img, size, size / 2, size / 5);
        // The chevron's tip sits at (15, 12) on the inner grid: 0.575 of the width, centred.
        let tip = pixel(&img, size, (0.57 * size as f32) as usize, size / 2);
        assert_eq!(tile[3], 255);
        let lum = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
        assert!(lum(tip) > lum(tile) + 200, "the mark stands out: {tip:?} vs {tile:?}");
    }
}
