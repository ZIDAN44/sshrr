//! Fonts: the platform's own UI and monospace faces, read from the system at startup.
//!
//! Nothing is bundled. Each candidate file is parsed with `skrifa` (the parser egui uses)
//! before it is handed to egui, which would panic on a file it can't read. When no system
//! face is found, egui's built-in fonts are used, and they stay behind the system faces as
//! fallbacks for symbols and emoji either way.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{FontData, FontDefinitions, FontFamily};

/// Family name for the semibold UI face.
pub const STRONG: &str = "strong";
/// Family name for the bold terminal face (falls back to the regular one).
pub const MONO_BOLD: &str = "mono-bold";

static HAS_MONO_BOLD: AtomicBool = AtomicBool::new(false);

/// Whether a real bold monospace face is loaded (otherwise bold is drawn by overstriking).
pub fn has_mono_bold() -> bool {
    HAS_MONO_BOLD.load(Ordering::Relaxed)
}

struct Candidates {
    ui: &'static [(&'static str, u32)],
    ui_strong: &'static [(&'static str, u32)],
    mono: &'static [(&'static str, u32)],
    /// Bold faces that pair with the mono face at the same index in `mono` (same metrics).
    mono_bold: &'static [(&'static str, u32)],
}

#[cfg(target_os = "windows")]
const CANDIDATES: Candidates = Candidates {
    ui: &[(r"C:\Windows\Fonts\segoeui.ttf", 0)],
    ui_strong: &[(r"C:\Windows\Fonts\seguisb.ttf", 0), (r"C:\Windows\Fonts\segoeuib.ttf", 0)],
    mono: &[(r"C:\Windows\Fonts\consola.ttf", 0), (r"C:\Windows\Fonts\CascadiaMono.ttf", 0)],
    mono_bold: &[(r"C:\Windows\Fonts\consolab.ttf", 0)],
};

#[cfg(target_os = "macos")]
const CANDIDATES: Candidates = Candidates {
    ui: &[("/System/Library/Fonts/SFNS.ttf", 0), ("/System/Library/Fonts/Helvetica.ttc", 0)],
    ui_strong: &[("/System/Library/Fonts/Helvetica.ttc", 1)],
    mono: &[("/System/Library/Fonts/Menlo.ttc", 0), ("/System/Library/Fonts/SFNSMono.ttf", 0)],
    mono_bold: &[("/System/Library/Fonts/Menlo.ttc", 1)],
};

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const CANDIDATES: Candidates = Candidates {
    ui: &[
        ("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", 0),
        ("/usr/share/fonts/noto/NotoSans-Regular.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
        ("/usr/share/fonts/TTF/DejaVuSans.ttf", 0),
    ],
    ui_strong: &[
        ("/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf", 0),
        ("/usr/share/fonts/noto/NotoSans-SemiBold.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
        ("/usr/share/fonts/TTF/DejaVuSans-Bold.ttf", 0),
    ],
    mono: &[("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 0), ("/usr/share/fonts/TTF/DejaVuSansMono.ttf", 0)],
    mono_bold: &[("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf", 0), ("/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf", 0)],
};

/// Read and validate a font file. `None` when missing or unparseable.
fn load(path: &str, index: u32) -> Option<FontData> {
    let bytes = std::fs::read(path).ok()?;
    if skrifa::FontRef::from_index(&bytes, index).is_err() {
        log::warn!("skipping unreadable font {path}");
        return None;
    }
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    Some(data)
}

fn first(list: &[(&str, u32)]) -> Option<(usize, FontData)> {
    list.iter().enumerate().find_map(|(i, (p, idx))| load(p, *idx).map(|d| (i, d)))
}

/// Install the system fonts into `ctx`.
pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let builtin_prop = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let builtin_mono = defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let ui = first(CANDIDATES.ui).map(|(_, d)| d);
    let strong = first(CANDIDATES.ui_strong).map(|(_, d)| d);
    let mono = first(CANDIDATES.mono);
    // A bold face is used only when it pairs with the chosen regular one (same metrics).
    let mono_bold = mono.as_ref().and_then(|(i, _)| CANDIDATES.mono_bold.get(*i)).and_then(|(p, idx)| load(p, *idx));

    let mut prop = Vec::new();
    if let Some(d) = ui {
        defs.font_data.insert("sys-ui".into(), d.into());
        prop.push("sys-ui".to_owned());
    }
    prop.extend(builtin_prop.iter().cloned());
    let mut strong_family = Vec::new();
    if let Some(d) = strong {
        defs.font_data.insert("sys-ui-strong".into(), d.into());
        strong_family.push("sys-ui-strong".to_owned());
    }
    strong_family.extend(prop.iter().cloned());

    let mut mono_family = Vec::new();
    if let Some((_, d)) = mono {
        defs.font_data.insert("sys-mono".into(), d.into());
        mono_family.push("sys-mono".to_owned());
    }
    mono_family.extend(builtin_mono.iter().cloned());
    let mut bold_family = Vec::new();
    if let Some(d) = mono_bold {
        defs.font_data.insert("sys-mono-bold".into(), d.into());
        bold_family.push("sys-mono-bold".to_owned());
        HAS_MONO_BOLD.store(true, Ordering::Relaxed);
    }
    bold_family.extend(mono_family.iter().cloned());

    defs.families.insert(FontFamily::Proportional, prop);
    defs.families.insert(FontFamily::Name(STRONG.into()), strong_family);
    defs.families.insert(FontFamily::Monospace, mono_family);
    defs.families.insert(FontFamily::Name(MONO_BOLD.into()), bold_family);
    ctx.set_fonts(defs);
}
