//! The icon set: line icons on a 24-unit grid with round caps, drawn with the painter so
//! the app ships no icon font or image files. Every icon uses the same stroke weight, so
//! they read as one family at 14–20 px.

use std::f32::consts::{PI, TAU};

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::theme::TOKENS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Server,
    User,
    Lock,
    Eye,
    EyeOff,
    Folder,
    Tag,
    Backspace,
    Plus,
    Minus,
    Close,
    Key,
    Certificate,
    SecurityKey,
    Search,
    Terminal,
    Shield,
    ShieldAlert,
    Settings,
    Connect,
    ChevronDown,
    ChevronRight,
    Copy,
    Trash,
    Edit,
    Refresh,
    Check,
    Alert,
    Info,
    Download,
}

/// Paints on a 24x24 design grid scaled into a rect.
struct Pen<'a> {
    p: &'a Painter,
    origin: Pos2,
    u: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.origin.x + x * self.u, self.origin.y + y * self.u)
    }

    fn cap(&self, p: Pos2) {
        self.p.circle_filled(p, self.stroke.width / 2.0, self.stroke.color);
    }

    /// An open polyline with round caps and joins.
    fn line(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|(x, y)| self.at(*x, *y)).collect();
        for p in &pts {
            self.cap(*p);
        }
        self.p.add(Shape::line(pts, self.stroke));
    }

    fn closed(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|(x, y)| self.at(*x, *y)).collect();
        for p in &pts {
            self.cap(*p);
        }
        self.p.add(Shape::closed_line(pts, self.stroke));
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.at(x, y), r * self.u, self.stroke);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.at(x, y), r * self.u, self.stroke.color);
    }

    /// Arc from angle `a0` to `a1` (radians, 0 = east, clockwise on screen).
    fn arc(&self, x: f32, y: f32, r: f32, a0: f32, a1: f32) {
        let n = ((a1 - a0).abs() / TAU * 32.0).ceil().max(4.0) as usize;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                (x + r * a.cos(), y + r * a.sin())
            })
            .collect();
        self.line(&pts);
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        let rect = Rect::from_two_pos(self.at(x0, y0), self.at(x1, y1));
        self.p.rect_stroke(rect, CornerRadius::same((r * self.u) as u8), self.stroke, StrokeKind::Middle);
    }
}

/// Draw `icon` centred in `rect` in `color`.
pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let u = s / 24.0;
    let origin = rect.center() - Vec2::splat(12.0 * u);
    let pen = Pen { p, origin, u, stroke: Stroke::new((2.0 * u).max(1.3), color) };
    draw(&pen, icon);
}

fn draw(pen: &Pen<'_>, icon: Icon) {
    match icon {
        Icon::Server => {
            pen.rect(3.0, 3.0, 21.0, 10.5, 2.5);
            pen.rect(3.0, 13.5, 21.0, 21.0, 2.5);
            pen.dot(7.0, 6.75, 1.1);
            pen.dot(7.0, 17.25, 1.1);
            pen.line(&[(11.0, 6.75), (17.0, 6.75)]);
            pen.line(&[(11.0, 17.25), (17.0, 17.25)]);
        }
        Icon::User => {
            pen.circle(12.0, 8.0, 4.0);
            pen.arc(12.0, 22.0, 8.0, PI + 0.25, TAU - 0.25);
        }
        Icon::Lock => {
            pen.rect(4.0, 11.0, 20.0, 21.0, 2.5);
            pen.arc(12.0, 11.0, 4.5, PI, TAU);
            pen.line(&[(7.5, 11.0), (7.5, 10.5)]);
            pen.line(&[(16.5, 11.0), (16.5, 10.5)]);
            pen.dot(12.0, 16.0, 1.3);
        }
        Icon::Eye | Icon::EyeOff => {
            pen.arc(12.0, 19.0, 11.0, PI + 0.68, TAU - 0.68);
            pen.arc(12.0, 5.0, 11.0, 0.68, PI - 0.68);
            pen.circle(12.0, 12.0, 3.0);
            if icon == Icon::EyeOff {
                pen.line(&[(3.0, 3.0), (21.0, 21.0)]);
            }
        }
        Icon::Folder => {
            pen.closed(&[(3.0, 7.0), (3.0, 5.0), (9.0, 5.0), (11.0, 7.5), (21.0, 7.5), (21.0, 19.0), (3.0, 19.0)]);
            pen.line(&[(3.0, 10.5), (21.0, 10.5)]);
        }
        Icon::Tag => {
            pen.closed(&[(3.0, 3.0), (11.5, 3.0), (21.0, 12.5), (12.5, 21.0), (3.0, 11.5)]);
            pen.dot(7.5, 7.5, 1.4);
        }
        Icon::Backspace => {
            pen.closed(&[(9.0, 5.0), (21.0, 5.0), (21.0, 19.0), (9.0, 19.0), (2.5, 12.0)]);
            pen.line(&[(12.0, 9.0), (17.0, 15.0)]);
            pen.line(&[(17.0, 9.0), (12.0, 15.0)]);
        }
        Icon::Plus => {
            pen.line(&[(12.0, 5.0), (12.0, 19.0)]);
            pen.line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Minus => pen.line(&[(5.0, 12.0), (19.0, 12.0)]),
        Icon::Close => {
            pen.line(&[(6.0, 6.0), (18.0, 18.0)]);
            pen.line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Key => {
            pen.circle(7.5, 16.5, 4.5);
            pen.line(&[(10.7, 13.3), (20.0, 4.0)]);
            pen.line(&[(17.0, 7.0), (20.0, 10.0)]);
            pen.line(&[(14.5, 9.5), (16.5, 11.5)]);
        }
        Icon::Certificate => {
            pen.rect(3.0, 4.0, 21.0, 16.0, 2.0);
            pen.line(&[(7.0, 8.5), (13.0, 8.5)]);
            pen.line(&[(7.0, 12.0), (10.5, 12.0)]);
            pen.circle(16.5, 13.0, 2.5);
            pen.line(&[(15.0, 15.5), (14.5, 21.0), (16.5, 19.5), (18.5, 21.0), (18.0, 15.5)]);
        }
        Icon::SecurityKey => {
            pen.rect(2.5, 7.0, 16.0, 17.0, 3.0);
            pen.rect(16.0, 9.5, 21.5, 14.5, 1.0);
            pen.circle(9.0, 12.0, 2.2);
        }
        Icon::Search => {
            pen.circle(10.5, 10.5, 6.5);
            pen.line(&[(15.5, 15.5), (20.5, 20.5)]);
        }
        Icon::Terminal => {
            pen.rect(2.5, 4.0, 21.5, 20.0, 2.5);
            pen.line(&[(6.5, 9.0), (10.0, 12.0), (6.5, 15.0)]);
            pen.line(&[(12.5, 15.5), (17.5, 15.5)]);
        }
        Icon::Shield | Icon::ShieldAlert => {
            pen.closed(&[(12.0, 2.5), (20.0, 5.5), (20.0, 11.5), (17.5, 17.0), (12.0, 21.5), (6.5, 17.0), (4.0, 11.5), (4.0, 5.5)]);
            if icon == Icon::Shield {
                pen.line(&[(8.5, 12.0), (11.0, 14.5), (15.5, 9.5)]);
            } else {
                pen.line(&[(12.0, 7.5), (12.0, 12.5)]);
                pen.dot(12.0, 16.0, 1.2);
            }
        }
        Icon::Settings => {
            // Three sliders.
            for (y, knob) in [(6.0, 15.0), (12.0, 8.0), (18.0, 13.0)] {
                pen.line(&[(3.0, y), (knob - 2.5, y)]);
                pen.line(&[(knob + 2.5, y), (21.0, y)]);
                pen.circle(knob, y, 2.5);
            }
        }
        Icon::Connect => {
            pen.line(&[(14.0, 4.0), (19.0, 4.0), (20.0, 5.0), (20.0, 19.0), (19.0, 20.0), (14.0, 20.0)]);
            pen.line(&[(3.5, 12.0), (14.5, 12.0)]);
            pen.line(&[(10.5, 8.0), (14.5, 12.0), (10.5, 16.0)]);
        }
        Icon::ChevronDown => pen.line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Icon::ChevronRight => pen.line(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
        Icon::Copy => {
            pen.rect(8.5, 8.5, 20.5, 20.5, 2.0);
            pen.line(&[(15.5, 5.5), (15.5, 4.5), (14.5, 3.5), (4.5, 3.5), (3.5, 4.5), (3.5, 14.5), (4.5, 15.5), (5.5, 15.5)]);
        }
        Icon::Trash => {
            pen.line(&[(3.5, 6.0), (20.5, 6.0)]);
            pen.line(&[(9.0, 6.0), (9.0, 3.5), (15.0, 3.5), (15.0, 6.0)]);
            pen.line(&[(5.5, 6.0), (6.5, 20.5), (17.5, 20.5), (18.5, 6.0)]);
            pen.line(&[(10.0, 10.5), (10.0, 16.5)]);
            pen.line(&[(14.0, 10.5), (14.0, 16.5)]);
        }
        Icon::Edit => {
            pen.closed(&[(16.5, 3.5), (20.5, 7.5), (8.5, 19.5), (3.5, 20.5), (4.5, 15.5)]);
            pen.line(&[(14.0, 6.0), (18.0, 10.0)]);
        }
        Icon::Refresh => {
            pen.arc(12.0, 12.0, 8.0, -PI / 2.0 + 0.5, 1.5 * PI - 0.2);
            pen.line(&[(15.5, 2.5), (16.0, 5.0), (13.5, 6.5)]);
        }
        Icon::Check => pen.line(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)]),
        Icon::Download => {
            pen.line(&[(12.0, 3.5), (12.0, 15.0)]);
            pen.line(&[(7.0, 10.5), (12.0, 15.5), (17.0, 10.5)]);
            pen.line(&[(4.0, 16.0), (4.0, 20.5), (20.0, 20.5), (20.0, 16.0)]);
        }
        Icon::Alert => {
            pen.closed(&[(12.0, 3.0), (21.5, 20.0), (2.5, 20.0)]);
            pen.line(&[(12.0, 9.5), (12.0, 14.0)]);
            pen.dot(12.0, 17.0, 1.2);
        }
        Icon::Info => {
            pen.circle(12.0, 12.0, 9.0);
            pen.line(&[(12.0, 11.0), (12.0, 16.5)]);
            pen.dot(12.0, 7.75, 1.2);
        }
    }
}

/// Allocate a square and draw an icon in it.
pub fn icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui.painter(), rect, icon, color);
    resp
}

/// A square host avatar: tinted background with the host's initials.
pub fn avatar(p: &Painter, rect: Rect, initials: &str, bg: Color32) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.26) as u8), bg);
    let size = rect.height() * if initials.chars().count() > 1 { 0.38 } else { 0.46 };
    p.text(rect.center(), egui::Align2::CENTER_CENTER, initials, egui::FontId::new(size, crate::theme::strong_family()), Color32::WHITE);
}

/// The app mark: a rounded square with a prompt chevron.
pub fn app_mark(p: &Painter, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.28) as u8), TOKENS.accent);
    let inner = rect.shrink(rect.width() * 0.2);
    paint(p, inner, Icon::ChevronRight, TOKENS.on_accent);
    let u = inner.width() / 24.0;
    p.line_segment(
        [pos2(inner.center().x + 1.0 * u, inner.center().y + 6.0 * u), pos2(inner.center().x + 9.0 * u, inner.center().y + 6.0 * u)],
        Stroke::new((2.0 * u).max(1.3), TOKENS.on_accent),
    );
}

/// A square, quiet icon button. `name` is its accessible name and tooltip.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, name: &str) -> Response {
    let pad = (size * 0.35).max(5.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(size + 2.0 * pad, size + 2.0 * pad), Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    if hovered {
        ui.painter().rect_filled(rect, CornerRadius::same(TOKENS.radius_sm), TOKENS.bg_raised);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(TOKENS.radius_sm), Stroke::new(1.5, TOKENS.focus), StrokeKind::Inside);
    }
    let color = if hovered { TOKENS.text } else { TOKENS.text_secondary };
    paint(ui.painter(), rect.shrink(pad), icon, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp.on_hover_text(name)
}
