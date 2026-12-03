//! Repository tasks, run as `cargo xtask <task>` (alias in `.cargo/config.toml`).
//!
//! - `icons [--check]`: render the app icon (`sshrr_ui::app_icon_rgba`) into `assets/app-icon/`:
//!   PNGs for Linux and macOS packaging and a multi-size `.ico` for Windows. `--check` fails if the
//!   committed files differ from what the renderer draws now (CI runs it).
//! - `installer-art <banner.bmp> <dialog.bmp>`: draw the Windows installer's top banner (493 × 58)
//!   and Welcome/Finish side panel (493 × 312) from the app mark, as 24-bit BMPs for WiX
//!   (`packaging/windows/package.ps1`).
//! - `screenshots`: render the README's screenshots and the social preview into `docs/images/`
//!   from the real app with a made-up vault (`shots.rs`).
//! - `version`: print the workspace version (`[workspace.package] version`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

mod shots;

/// Sizes written as `assets/app-icon/png/sshrr-<size>.png`. 1024 is the macOS `icon_512x512@2x`.
const PNG_SIZES: [u32; 9] = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
/// Sizes packed into `sshrr.ico` (Windows uses 16 to 256; 256 is the largest an ICO entry holds).
const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("icons") => icons(args.iter().any(|a| a == "--check")),
        Some("installer-art") => match (args.get(1), args.get(2)) {
            (Some(banner), Some(dialog)) => installer_art(Path::new(banner), Path::new(dialog)),
            _ => bail!("usage: cargo xtask installer-art <banner.bmp> <dialog.bmp>"),
        },
        Some("screenshots") => shots::screenshots(&root()),
        Some("version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => bail!(
            "usage: cargo xtask icons [--check] | cargo xtask installer-art <banner.bmp> <dialog.bmp> | cargo xtask screenshots | cargo xtask version"
        ),
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default()
}

fn icons(check: bool) -> Result<()> {
    let dir = root().join("assets/app-icon");
    let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for size in PNG_SIZES {
        files.push((dir.join(format!("png/sshrr-{size}.png")), encode_png(size)?));
    }
    let entries = ICO_SIZES.iter().map(|&s| Ok((s, encode_png(s)?))).collect::<Result<Vec<_>>>()?;
    files.push((dir.join("sshrr.ico"), ico(&entries)));

    let mut stale = Vec::new();
    for (path, bytes) in &files {
        let same = std::fs::read(path).is_ok_and(|old| &old == bytes);
        if check {
            if !same {
                stale.push(path.display().to_string());
            }
        } else if !same {
            std::fs::create_dir_all(path.parent().context("icon path has a parent")?)?;
            std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))?;
            println!("wrote {}", path.display());
        }
    }
    if !stale.is_empty() {
        bail!("app icons are out of date; run `cargo xtask icons`:\n  {}", stale.join("\n  "));
    }
    if check {
        println!("app icons are up to date");
    }
    Ok(())
}

fn encode_png(size: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    let mut w = enc.write_header()?;
    w.write_image_data(&sshrr_ui::app_icon_rgba(size))?;
    w.finish()?;
    Ok(out)
}

/// An ICO file whose entries are PNG images (supported since Windows Vista).
fn ico(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * u32::from(count);
    for (size, png) in entries {
        // 0 means 256 in the one-byte width and height fields.
        let dim = u8::try_from(*size).unwrap_or(0);
        let len = u32::try_from(png.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += len;
    }
    for (_, png) in entries {
        out.extend_from_slice(png);
    }
    out
}

/// An RGB canvas for the installer bitmaps.
struct Canvas {
    width: usize,
    height: usize,
    rgb: Vec<[u8; 3]>,
}

impl Canvas {
    fn new(width: usize, height: usize, fill: [u8; 3]) -> Self {
        Self { width, height, rgb: vec![fill; width * height] }
    }

    fn fill_rect(&mut self, x0: usize, y0: usize, w: usize, h: usize, color: [u8; 3]) {
        for y in y0..(y0 + h).min(self.height) {
            for x in x0..(x0 + w).min(self.width) {
                self.rgb[y * self.width + x] = color;
            }
        }
    }

    /// Composite the app icon (straight alpha) with its top-left corner at (x0, y0).
    fn draw_icon(&mut self, x0: usize, y0: usize, size: u32) {
        let icon = sshrr_ui::app_icon_rgba(size);
        let n = size as usize;
        for y in 0..n {
            for x in 0..n {
                let (cx, cy) = (x0 + x, y0 + y);
                if cx >= self.width || cy >= self.height {
                    continue;
                }
                let i = (y * n + x) * 4;
                let a = f32::from(icon[i + 3]) / 255.0;
                let dst = &mut self.rgb[cy * self.width + cx];
                for c in 0..3 {
                    dst[c] = (f32::from(icon[i + c]) * a + f32::from(dst[c]) * (1.0 - a)).round() as u8;
                }
            }
        }
    }

    /// A bottom-up, 24-bit BMP with rows padded to 4 bytes.
    fn bmp(&self) -> Vec<u8> {
        let row = (self.width * 3).div_ceil(4) * 4;
        let data_len = u32::try_from(row * self.height).unwrap_or(u32::MAX);
        let (w, h) = (u32::try_from(self.width).unwrap_or(0), u32::try_from(self.height).unwrap_or(0));
        let mut out = Vec::with_capacity(54 + row * self.height);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(54 + data_len).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        for y in (0..self.height).rev() {
            for x in 0..self.width {
                let [r, g, b] = self.rgb[y * self.width + x];
                out.extend_from_slice(&[b, g, r]);
            }
            out.resize(out.len() + row - self.width * 3, 0);
        }
        out
    }
}

/// WiX draws black text on the left of the banner and on the right of the side panel's dialog,
/// so both stay white there; the mark sits on the free side.
fn installer_art(banner: &Path, dialog: &Path) -> Result<()> {
    const WHITE: [u8; 3] = [255, 255, 255];
    // The app's sidebar colour (theme::TOKENS.bg_sidebar).
    const PANEL: [u8; 3] = [0x13, 0x16, 0x1e];

    let mut top = Canvas::new(493, 58, WHITE);
    top.draw_icon(493 - 46 - 8, 6, 46);
    std::fs::write(banner, top.bmp()).with_context(|| format!("writing {}", banner.display()))?;

    // The Welcome and Finish pages put their text from x = 135 of 370 dialog units (180 px).
    let mut side = Canvas::new(493, 312, WHITE);
    side.fill_rect(0, 0, 164, 312, PANEL);
    side.draw_icon((164 - 96) / 2, 56, 96);
    std::fs::write(dialog, side.bmp()).with_context(|| format!("writing {}", dialog.display()))?;
    println!("wrote {} and {}", banner.display(), dialog.display());
    Ok(())
}
