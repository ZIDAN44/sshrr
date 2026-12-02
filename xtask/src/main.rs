//! Repository tasks, run as `cargo xtask <task>` (alias in `.cargo/config.toml`).
//!
//! - `icons [--check]`: render the app icon (`sshrr_ui::app_icon_rgba`) into `assets/app-icon/`:
//!   PNGs for Linux and macOS packaging and a multi-size `.ico` for Windows. `--check` fails if the
//!   committed files differ from what the renderer draws now (CI runs it).
//! - `version`: print the workspace version (`[workspace.package] version`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Sizes written as `assets/app-icon/png/sshrr-<size>.png`. 1024 is the macOS `icon_512x512@2x`.
const PNG_SIZES: [u32; 9] = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
/// Sizes packed into `sshrr.ico` (Windows uses 16 to 256; 256 is the largest an ICO entry holds).
const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("icons") => icons(args.iter().any(|a| a == "--check")),
        Some("version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => bail!("usage: cargo xtask icons [--check] | cargo xtask version"),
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
