//! sshrr-ui: the egui desktop interface — vault, host editor, keychain and terminal tabs.

mod app;
mod dialogs;
mod editor;
mod fonts;
mod icons;
mod keychain;
mod session;
mod settings;
mod terminal_view;
mod theme;
mod vault;
mod widgets;

pub use app::{AppOptions, SshrrApp};

/// The window icon: the host badge, drawn in code.
pub fn window_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let bg = [0x0e, 0x4f, 0x80, 0xff];
    let fg = [0xff, 0xff, 0xff, 0xff];
    let radius = 14.0_f32;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square.
            let cx = fx.clamp(radius, size as f32 - radius);
            let cy = fy.clamp(radius, size as f32 - radius);
            let inside = (fx - cx).powi(2) + (fy - cy).powi(2) <= radius * radius;
            if !inside {
                continue;
            }
            // Two server slabs with three "lights".
            let in_slab = (14..58).contains(&x) && ((14..29).contains(&y) || (35..50).contains(&y));
            let light = in_slab && [22usize, 29, 36].iter().any(|lx| x.abs_diff(*lx) <= 2) && (y.abs_diff(21) <= 2 || y.abs_diff(42) <= 2);
            let px = if in_slab && !light { fg } else { bg };
            rgba[(y * size + x) * 4..(y * size + x) * 4 + 4].copy_from_slice(&px);
        }
    }
    egui::IconData { rgba, width: size as u32, height: size as u32 }
}
