//! Design tokens and the egui style built from them. Panels take every colour, radius and
//! font from here, so a new theme only changes this file.
//!
//! Colour has one job per token. Text tokens are checked at 4.5:1 or better against every
//! surface they sit on; field borders and the focus ring at 3:1. Status colours (good,
//! warning, critical) are reserved for state and always ship with an icon and words. Host
//! avatars use the three hues that stay distinct for every pair under colour-vision
//! deficiency, and always carry the host's initials too.

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, Visuals};
use sshrr_term::{Palette, Rgb};

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    // Surfaces, darkest to lightest.
    pub bg_terminal: Color32,
    pub bg_window: Color32,
    pub bg_field: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_raised: Color32,
    pub bg_selected: Color32,
    // Lines.
    pub border_subtle: Color32,
    pub border: Color32,
    pub focus: Color32,
    // Text.
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    // Accent.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    // Status (reserved).
    pub good: Color32,
    pub warning: Color32,
    pub critical: Color32,
    pub critical_fill: Color32,
    pub critical_soft: Color32,
    pub warning_soft: Color32,
    /// Host avatar backgrounds (white initials on top).
    pub avatars: [Color32; 3],
    // Geometry.
    pub radius_sm: u8,
    pub radius_md: u8,
    pub radius_lg: u8,
    pub field_height: f32,
}

pub const TOKENS: Tokens = Tokens {
    bg_terminal: Color32::from_rgb(0x0c, 0x0e, 0x13),
    bg_window: Color32::from_rgb(0x0f, 0x11, 0x17),
    bg_field: Color32::from_rgb(0x10, 0x13, 0x1a),
    bg_sidebar: Color32::from_rgb(0x13, 0x16, 0x1e),
    bg_card: Color32::from_rgb(0x19, 0x1d, 0x27),
    bg_raised: Color32::from_rgb(0x22, 0x27, 0x36),
    bg_selected: Color32::from_rgb(0x2a, 0x28, 0x50),
    border_subtle: Color32::from_rgb(0x25, 0x2a, 0x37),
    border: Color32::from_rgb(0x61, 0x6b, 0x86),
    focus: Color32::from_rgb(0x8f, 0x84, 0xff),
    text: Color32::from_rgb(0xe8, 0xea, 0xf1),
    text_secondary: Color32::from_rgb(0xb0, 0xb6, 0xc6),
    text_muted: Color32::from_rgb(0x8f, 0x97, 0xab),
    accent: Color32::from_rgb(0x66, 0x56, 0xe8),
    accent_hover: Color32::from_rgb(0x75, 0x66, 0xf2),
    accent_text: Color32::from_rgb(0xb1, 0xa8, 0xff),
    accent_soft: Color32::from_rgb(0x26, 0x22, 0x4d),
    on_accent: Color32::WHITE,
    good: Color32::from_rgb(0x56, 0xd3, 0x64),
    warning: Color32::from_rgb(0xe3, 0xb3, 0x41),
    critical: Color32::from_rgb(0xff, 0x7b, 0x72),
    critical_fill: Color32::from_rgb(0xc9, 0x3c, 0x37),
    critical_soft: Color32::from_rgb(0x3a, 0x1d, 0x22),
    warning_soft: Color32::from_rgb(0x36, 0x2c, 0x14),
    avatars: [Color32::from_rgb(0x39, 0x87, 0xe5), Color32::from_rgb(0xd9, 0x59, 0x26), Color32::from_rgb(0x19, 0x9e, 0x70)],
    radius_sm: 6,
    radius_md: 10,
    radius_lg: 14,
    field_height: 40.0,
};

/// Font family for headings and emphasis (the system UI font's semibold face).
pub fn strong_family() -> FontFamily {
    FontFamily::Name(crate::fonts::STRONG.into())
}

pub fn display_font() -> FontId {
    FontId::new(24.0, strong_family())
}

pub fn title_font() -> FontId {
    FontId::new(18.0, strong_family())
}

pub fn heading_font() -> FontId {
    FontId::new(15.0, strong_family())
}

pub fn body_font() -> FontId {
    FontId::proportional(14.0)
}

pub fn small_font() -> FontId {
    FontId::proportional(12.5)
}

pub fn label_font() -> FontId {
    FontId::new(11.5, strong_family())
}

/// Apply the theme to the whole context.
pub fn apply(ctx: &egui::Context) {
    let t = TOKENS;
    let mut v = Visuals::dark();
    v.panel_fill = t.bg_window;
    v.window_fill = t.bg_card;
    v.extreme_bg_color = t.bg_field;
    v.faint_bg_color = t.bg_card;
    v.code_bg_color = t.bg_field;
    v.hyperlink_color = t.accent_text;
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.critical;
    v.selection.bg_fill = t.accent.gamma_multiply(0.6);
    v.selection.stroke = Stroke::new(1.0, t.text);
    v.window_corner_radius = CornerRadius::same(t.radius_lg);
    v.window_stroke = Stroke::new(1.0, t.border_subtle);
    v.window_shadow = egui::Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(140) };
    v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 20, spread: 0, color: Color32::from_black_alpha(120) };
    v.menu_corner_radius = CornerRadius::same(t.radius_md);
    v.text_cursor.stroke = Stroke::new(2.0, t.focus);
    v.striped = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.bg_card;
    w.noninteractive.weak_bg_fill = t.bg_card;
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_secondary);
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.border_subtle);
    w.noninteractive.corner_radius = CornerRadius::same(t.radius_sm);
    for (state, bg, border, fg) in [
        (&mut w.inactive, t.bg_raised, t.border_subtle, t.text),
        (&mut w.hovered, t.bg_raised, t.border, t.text),
        (&mut w.active, t.bg_selected, t.focus, t.text),
        (&mut w.open, t.bg_raised, t.border, t.text),
    ] {
        state.bg_fill = bg;
        state.weak_bg_fill = bg;
        state.bg_stroke = Stroke::new(1.0, border);
        state.fg_stroke = Stroke::new(1.5, fg);
        state.corner_radius = CornerRadius::same(t.radius_sm);
        state.expansion = 0.0;
    }
    // Slider rails and check boxes use the inactive fill: keep them visible on cards.
    w.inactive.bg_fill = Color32::from_rgb(0x2e, 0x34, 0x47);
    w.inactive.bg_stroke = Stroke::new(1.0, t.border);
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.window_margin = Margin::same(20);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.icon_width = 18.0;
        style.spacing.icon_width_inner = 10.0;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating = true;
        style.text_styles.insert(egui::TextStyle::Body, body_font());
        style.text_styles.insert(egui::TextStyle::Button, body_font());
        style.text_styles.insert(egui::TextStyle::Small, small_font());
        style.text_styles.insert(egui::TextStyle::Heading, title_font());
        style.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

/// A rounded card (the editor's Address / General / SSH boxes).
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(TOKENS.bg_card)
        .stroke(Stroke::new(1.0, TOKENS.border_subtle))
        .corner_radius(CornerRadius::same(TOKENS.radius_lg))
        .inner_margin(Margin::symmetric(18, 16))
}

/// The terminal palette matching this theme.
pub fn terminal_palette() -> Palette {
    let t = TOKENS;
    let rgb = |c: Color32| Rgb::new(c.r(), c.g(), c.b());
    Palette {
        foreground: Rgb::new(0xdc, 0xdf, 0xe8),
        background: rgb(t.bg_terminal),
        cursor: rgb(t.focus),
        selection_bg: Rgb::new(0x3b, 0x35, 0x80),
        selection_fg: Rgb::new(0xff, 0xff, 0xff),
        ..Palette::default()
    }
}

pub fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// The avatar colour for a host: stable for its id.
pub fn avatar_color(id: uuid::Uuid) -> Color32 {
    let n = id.as_u128().wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 64;
    TOKENS.avatars[(n % TOKENS.avatars.len() as u128) as usize]
}

/// One or two letters for a host avatar, from its name.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut out: String = match words.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect(),
        [first, second, ..] => first.chars().take(1).chain(second.chars().take(1)).collect(),
    };
    out = out.to_uppercase();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_come_from_the_first_two_words() {
        assert_eq!(initials("web-prod-1"), "WP");
        assert_eq!(initials("db"), "DB");
        assert_eq!(initials("postgres@db.internal"), "PD");
        assert_eq!(initials("--"), "?");
    }
}
