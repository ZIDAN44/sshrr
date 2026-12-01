//! Shared widgets in the app's style: outlined fields with a leading icon, buttons, chips,
//! status messages and menu rows. Each exposes an accessible role and a name that starts
//! with its visible label.

use egui::{
    Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::{self, TOKENS};

/// An outlined text field. The hint doubles as the accessible name.
pub struct Field<'a> {
    text: &'a mut String,
    hint: &'a str,
    icon: Option<Icon>,
    password: Option<&'a mut bool>,
    multiline: Option<usize>,
    monospace: bool,
    id_salt: Option<&'a str>,
    trailing: Option<&'a str>,
}

impl<'a> Field<'a> {
    pub fn new(text: &'a mut String, hint: &'a str) -> Self {
        Self { text, hint, icon: None, password: None, multiline: None, monospace: false, id_salt: None, trailing: None }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Hide the text; `visible` toggles with the eye button.
    pub fn password(mut self, visible: &'a mut bool) -> Self {
        self.password = Some(visible);
        self
    }

    pub fn multiline(mut self, rows: usize) -> Self {
        self.multiline = Some(rows);
        self
    }

    pub fn monospace(mut self) -> Self {
        self.monospace = true;
        self
    }

    pub fn id_salt(mut self, salt: &'a str) -> Self {
        self.id_salt = Some(salt);
        self
    }

    /// Muted text at the right end of the field (a keyboard hint, a unit).
    pub fn trailing(mut self, text: &'a str) -> Self {
        self.trailing = Some(text);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        match self.multiline {
            Some(rows) => self.show_multiline(ui, rows),
            None => self.show_single(ui),
        }
    }

    fn style<'t>(hint: &str, monospace: bool, id_salt: Option<&str>, edit: TextEdit<'t>) -> TextEdit<'t> {
        let mut edit = edit.hint_text(RichText::new(hint).color(TOKENS.text_muted)).frame(egui::Frame::NONE).text_color(TOKENS.text);
        if monospace {
            edit = edit.font(egui::TextStyle::Monospace);
        }
        if let Some(salt) = id_salt {
            edit = edit.id_salt(salt);
        }
        edit
    }

    fn show_single(self, ui: &mut Ui) -> Response {
        let Field { text, hint, icon, password, monospace, id_salt, trailing, .. } = self;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOKENS.field_height), Sense::hover());
        let radius = CornerRadius::same(TOKENS.radius_md);
        ui.painter().rect_filled(rect, radius, TOKENS.bg_field);
        let inner = rect.shrink2(vec2(12.0, 0.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        child.spacing_mut().item_spacing.x = 8.0;
        if let Some(icon) = icon {
            icons::icon(&mut child, icon, 16.0, TOKENS.text_muted);
        }
        let right = match (&password, trailing) {
            (Some(_), _) => 34.0,
            (None, Some(t)) => 12.0 + 7.5 * t.chars().count() as f32,
            _ => 0.0,
        };
        let hidden = password.as_ref().is_some_and(|v| !**v);
        let edit = Self::style(hint, monospace, id_salt, TextEdit::singleline(text))
            .password(hidden)
            // No inner margin: the row centres the text vertically in the field.
            .margin(egui::Margin::ZERO)
            .align(Align2::LEFT_CENTER)
            .desired_width((child.available_width() - right).max(40.0));
        let resp = child.add(edit);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, hint));
        if let Some(visible) = password {
            let (icon, name) = if *visible { (Icon::EyeOff, "Hide password") } else { (Icon::Eye, "Show password") };
            child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::icon_button(ui, icon, 16.0, name).clicked() {
                    *visible = !*visible;
                }
            });
        } else if let Some(t) = trailing {
            child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(t).font(theme::small_font()).color(TOKENS.text_muted));
            });
        }
        // Clicking anywhere in the field focuses the text.
        let bg = ui.interact(rect, resp.id.with("field-bg"), Sense::click());
        if bg.clicked() {
            resp.request_focus();
        }
        outline(ui, rect, radius, resp.has_focus(), bg.hovered() || resp.hovered());
        resp
    }

    fn show_multiline(self, ui: &mut Ui, rows: usize) -> Response {
        let Field { text, hint, monospace, id_salt, .. } = self;
        let radius = CornerRadius::same(TOKENS.radius_md);
        let width = ui.available_width();
        let out = egui::Frame::new().fill(TOKENS.bg_field).corner_radius(radius).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(width - 24.0);
            let edit = Self::style(hint, monospace, id_salt, TextEdit::multiline(text)).desired_rows(rows).desired_width(f32::INFINITY);
            ui.add(edit)
        });
        let resp = out.inner;
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, hint));
        outline(ui, out.response.rect, radius, resp.has_focus(), resp.hovered());
        resp
    }
}

fn outline(ui: &Ui, rect: Rect, radius: CornerRadius, focused: bool, hovered: bool) {
    let stroke = if focused {
        Stroke::new(1.5, TOKENS.focus)
    } else if hovered {
        Stroke::new(1.0, TOKENS.text_muted)
    } else {
        Stroke::new(1.0, TOKENS.border)
    };
    ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
}

/// A field-shaped row with a label on the left and the current value on the right
/// (Backspace: Default). Clicking it opens `menu`.
pub fn select_row(ui: &mut Ui, icon: Icon, label: &str, value: &str, menu: impl FnOnce(&mut Ui)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TOKENS.field_height), Sense::click());
    let radius = CornerRadius::same(TOKENS.radius_md);
    let p = ui.painter();
    p.rect_filled(rect, radius, if resp.hovered() { TOKENS.bg_raised } else { TOKENS.bg_field });
    outline(ui, rect, radius, resp.has_focus(), resp.hovered());
    let p = ui.painter();
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0)), icon, TOKENS.text_muted);
    p.text(pos2(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER, label, theme::body_font(), TOKENS.text_secondary);
    let chevron = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(14.0, 14.0));
    icons::paint(p, chevron, Icon::ChevronDown, TOKENS.text_muted);
    p.text(pos2(chevron.left() - 6.0, rect.center().y), Align2::RIGHT_CENTER, value, theme::body_font(), TOKENS.text);
    let info = format!("{label}: {value}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &info));
    egui::Popup::menu(&resp).width(rect.width()).show(menu);
    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

fn button(ui: &mut Ui, kind: Kind, icon: Option<Icon>, text: &str) -> Response {
    let font = theme::body_font();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let icon_w = if icon.is_some() { 16.0 + 8.0 } else { 0.0 };
    let pad = if text.is_empty() { 9.0 } else { 14.0 };
    let size = vec2(galley.size().x + icon_w + 2.0 * pad, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (fill, fg, border) = match kind {
        Kind::Primary => (if hovered { TOKENS.accent_hover } else { TOKENS.accent }, TOKENS.on_accent, None),
        Kind::Danger => (if hovered { TOKENS.critical_fill.gamma_multiply(1.1) } else { TOKENS.critical_fill }, Color32::WHITE, None),
        Kind::Secondary => (if hovered { TOKENS.bg_raised } else { TOKENS.bg_card }, TOKENS.text, Some(TOKENS.border)),
        Kind::Ghost => (if hovered { TOKENS.bg_raised } else { Color32::TRANSPARENT }, TOKENS.text_secondary, None),
    };
    let radius = CornerRadius::same(TOKENS.radius_sm + 2);
    let rect_draw = if pressed { rect.shrink(0.5) } else { rect };
    let p = ui.painter();
    p.rect_filled(rect_draw, radius, fill);
    if let Some(b) = border {
        p.rect_stroke(rect_draw, radius, Stroke::new(1.0, b), StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), CornerRadius::same(TOKENS.radius_sm + 4), Stroke::new(1.5, TOKENS.focus), StrokeKind::Outside);
    }
    let mut x = rect.left() + pad;
    if let Some(icon) = icon {
        icons::paint(p, Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)), icon, fg);
        x += icon_w;
    }
    p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The accent button: one per view, for the main action.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, Kind::Primary, None, text)
}

pub fn primary_icon_button(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    button(ui, Kind::Primary, Some(icon), text)
}

pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, Kind::Secondary, None, text)
}

pub fn secondary_icon_button(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    button(ui, Kind::Secondary, Some(icon), text)
}

pub fn ghost_button(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    button(ui, Kind::Ghost, Some(icon), text)
}

pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    button(ui, Kind::Danger, None, text)
}

/// A tag chip with a remove (×) button. Returns true when removed.
pub fn chip(ui: &mut Ui, text: &str, remove_name: &str) -> bool {
    let mut removed = false;
    egui::Frame::new()
        .fill(TOKENS.accent_soft)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin { left: 10, right: 2, top: 1, bottom: 1 })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label(RichText::new(text).color(TOKENS.accent_text).font(theme::small_font()));
                removed = icons::icon_button(ui, Icon::Close, 10.0, remove_name).clicked();
            });
        });
    removed
}

/// Card heading ("Address", "General").
pub fn card_heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::heading_font()).color(TOKENS.text));
    ui.add_space(2.0);
}

/// A small uppercase section label (sidebar groups, form sections).
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).font(theme::label_font()).color(TOKENS.text_muted).extra_letter_spacing(0.6));
}

/// Plain help text.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::small_font()).color(TOKENS.text_muted));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Good,
    Warning,
    Critical,
    Info,
}

impl Status {
    pub fn color(self) -> Color32 {
        match self {
            Self::Good => TOKENS.good,
            Self::Warning => TOKENS.warning,
            Self::Critical => TOKENS.critical,
            Self::Info => TOKENS.accent_text,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Good => Icon::Check,
            Self::Warning => Icon::Alert,
            Self::Critical => Icon::Alert,
            Self::Info => Icon::Info,
        }
    }
}

/// A status line: icon + text, so colour is never the only signal.
pub fn status(ui: &mut Ui, kind: Status, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icons::icon(ui, kind.icon(), 15.0, kind.color());
        ui.add(egui::Label::new(RichText::new(text).color(if kind == Status::Info { TOKENS.text_secondary } else { kind.color() })).wrap());
    });
}

/// A tinted banner with an icon (host key changed, keychain unavailable).
pub fn banner(ui: &mut Ui, kind: Status, title: &str, body: &str) {
    let fill = match kind {
        Status::Critical => TOKENS.critical_soft,
        Status::Warning => TOKENS.warning_soft,
        _ => TOKENS.accent_soft,
    };
    egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(TOKENS.radius_md)).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            icons::icon(ui, kind.icon(), 18.0, kind.color());
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(theme::heading_font()).color(kind.color()));
                ui.add(egui::Label::new(RichText::new(body).color(TOKENS.text)).wrap());
            });
        });
    });
}

/// A menu row with an icon, a title and an optional subtitle.
pub fn menu_item(ui: &mut Ui, icon: Icon, title: &str, subtitle: Option<&str>) -> Response {
    let width = ui.available_width().max(240.0);
    let height = if subtitle.is_some() { 46.0 } else { 34.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(rect, CornerRadius::same(TOKENS.radius_sm), TOKENS.bg_raised);
    }
    icons::paint(p, Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0)), icon, TOKENS.text_secondary);
    let x = rect.left() + 38.0;
    match subtitle {
        Some(sub) => {
            p.text(pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, title, theme::body_font(), TOKENS.text);
            p.text(pos2(x, rect.center().y + 10.0), Align2::LEFT_CENTER, sub, theme::small_font(), TOKENS.text_muted);
        }
        None => {
            p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, title, theme::body_font(), TOKENS.text);
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, title));
    resp
}

/// A keyboard shortcut hint drawn as a keycap ("Ctrl+K").
pub fn keycap(ui: &mut Ui, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_owned(), theme::small_font(), TOKENS.text_secondary);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 22.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(5), TOKENS.bg_raised);
    p.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0, TOKENS.border_subtle), StrokeKind::Inside);
    p.line_segment(
        [pos2(rect.left() + 3.0, rect.bottom() - 1.0), pos2(rect.right() - 3.0, rect.bottom() - 1.0)],
        Stroke::new(1.0, TOKENS.border_subtle),
    );
    p.galley(pos2(rect.left() + 6.0, rect.center().y - g.size().y / 2.0), g, TOKENS.text_secondary);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}
