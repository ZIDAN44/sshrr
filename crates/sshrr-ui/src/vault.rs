//! The hosts page, the known-hosts page and the card widget they share.

use egui::{Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use sshrr_core::{Host, Vault};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::theme::{self, TOKENS};
use crate::widgets::{self, Field};

const CARD_MIN_W: f32 = 300.0;
const CARD_H: f32 = 74.0;
const GAP: f32 = 12.0;

/// What sits on the left of a card.
pub enum Badge<'a> {
    /// Host initials on a stable colour.
    Avatar {
        initials: &'a str,
        color: Color32,
    },
    Icon(Icon),
}

/// A clickable card: badge, title, subtitle (monospace when `mono`), optional tags.
pub struct Card<'a> {
    pub badge: Badge<'a>,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub mono: bool,
    pub tags: &'a [String],
    pub selected: bool,
    /// Shown as a green dot plus "connected" in the accessible name.
    pub connected: bool,
}

pub struct CardResponse {
    pub card: egui::Response,
    /// The hover "Connect" button, when the card has one.
    pub connect: Option<egui::Response>,
}

impl Card<'_> {
    pub fn show(self, ui: &mut Ui, width: f32, with_connect: bool) -> CardResponse {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, CARD_H), Sense::click());
        let radius = CornerRadius::same(TOKENS.radius_lg);
        let hovered = resp.hovered();
        let p = ui.painter();
        p.rect_filled(rect, radius, if hovered { TOKENS.bg_raised } else { TOKENS.bg_card });
        let border = if self.selected {
            Stroke::new(1.5, TOKENS.accent_text)
        } else if resp.has_focus() {
            Stroke::new(1.5, TOKENS.focus)
        } else {
            Stroke::new(1.0, TOKENS.border_subtle)
        };
        p.rect_stroke(rect, radius, border, StrokeKind::Inside);

        let badge = Rect::from_min_size(rect.min + vec2(14.0, 15.0), vec2(44.0, 44.0));
        match self.badge {
            Badge::Avatar { initials, color } => icons::avatar(p, badge, initials, color),
            Badge::Icon(icon) => {
                p.rect_filled(badge, CornerRadius::same(12), TOKENS.accent_soft);
                icons::paint(p, badge.shrink(12.0), icon, TOKENS.accent_text);
            }
        }
        if self.connected {
            let c = badge.right_bottom() - vec2(2.0, 2.0);
            p.circle_filled(c, 6.0, if hovered { TOKENS.bg_raised } else { TOKENS.bg_card });
            p.circle_filled(c, 4.0, TOKENS.good);
        }

        let connect_w = if with_connect { 44.0 } else { 0.0 };
        let x = badge.right() + 14.0;
        let max_w = (rect.right() - x - 12.0 - connect_w).max(20.0);
        let title = one_line(p, self.title, theme::heading_font(), TOKENS.text, max_w);
        let sub_font = if self.mono { egui::FontId::monospace(12.0) } else { theme::small_font() };
        let has_tags = !self.tags.is_empty();
        let top = if has_tags { rect.top() + 11.0 } else { rect.top() + 17.0 };
        p.galley(pos2(x, top), title, TOKENS.text);
        p.galley(pos2(x, top + 22.0), one_line(p, self.subtitle, sub_font, TOKENS.text_muted, max_w), TOKENS.text_muted);
        if has_tags {
            let mut tx = x;
            for tag in self.tags.iter().take(4) {
                let g = p.layout_no_wrap(tag.clone(), egui::FontId::proportional(11.0), TOKENS.text_secondary);
                let w = g.size().x + 12.0;
                if tx + w > x + max_w {
                    break;
                }
                let pill = Rect::from_min_size(pos2(tx, top + 42.0), vec2(w, 16.0));
                p.rect_filled(pill, CornerRadius::same(8), TOKENS.bg_selected);
                p.galley(pos2(tx + 6.0, pill.center().y - g.size().y / 2.0), g, TOKENS.text_secondary);
                tx += w + 4.0;
            }
        }

        let connect = with_connect.then(|| {
            let r = Rect::from_center_size(pos2(rect.right() - 30.0, rect.center().y), vec2(34.0, 34.0));
            let c = ui.interact(r, resp.id.with("connect"), Sense::click());
            if hovered || c.hovered() || c.has_focus() {
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(TOKENS.radius_sm + 2), if c.hovered() { TOKENS.accent_hover } else { TOKENS.accent });
                icons::paint(p, r.shrink(9.0), Icon::Connect, TOKENS.on_accent);
            }
            let name = format!("Connect to {}", self.title);
            c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            c.on_hover_text("Connect")
        });

        let mut info = format!("{}, {}", self.title, self.subtitle);
        if self.connected {
            info.push_str(", connected");
        }
        if has_tags {
            info.push_str(&format!(", tags {}", self.tags.join(", ")));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &info));
        CardResponse { card: resp, connect }
    }
}

/// Lay out text on one line, eliding with "…" when too wide.
fn one_line(p: &egui::Painter, text: &str, font: egui::FontId, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
    p.layout_job(job)
}

/// How many cards fit across, and how wide each is.
pub fn grid(available: f32) -> (usize, f32) {
    let cols = (((available + GAP) / (CARD_MIN_W + GAP)).floor() as usize).max(1);
    let width = ((available - GAP * (cols - 1) as f32) / cols as f32).floor();
    (cols, width)
}

/// Lay `n` cards out in rows; `card(ui, index, width)` draws one.
pub fn card_grid(ui: &mut Ui, n: usize, mut card: impl FnMut(&mut Ui, usize, f32)) {
    let (cols, width) = grid(ui.available_width());
    for row in 0..n.div_ceil(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for i in row * cols..((row + 1) * cols).min(n) {
                card(ui, i, width);
            }
        });
        ui.add_space(GAP - ui.spacing().item_spacing.y);
    }
}

/// What the user did on the hosts page.
pub enum HostsAction {
    New,
    Edit(Uuid),
    Connect(Uuid),
    Duplicate(Uuid),
    Delete(Uuid),
    QuickConnect(String),
}

pub struct HostsPage {
    pub search: String,
    pub group: Option<Uuid>,
    /// Put the keyboard in the search field next frame.
    pub focus_search: bool,
}

impl HostsPage {
    pub fn new() -> Self {
        Self { search: String::new(), group: None, focus_search: false }
    }

    pub fn ui(&mut self, ui: &mut Ui, vault: &Vault, selected: Option<Uuid>, connected: &[Uuid]) -> Option<HostsAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Hosts").font(theme::display_font()).color(TOKENS.text));
                let n = vault.hosts.len();
                ui.label(RichText::new(format!("{n} saved host{}", if n == 1 { "" } else { "s" })).color(TOKENS.text_muted));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_icon_button(ui, Icon::Plus, "New host").on_hover_text("Ctrl+Shift+N").clicked() {
                    action = Some(HostsAction::New);
                }
            });
        });
        ui.add_space(14.0);

        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let resp = Field::new(&mut self.search, "Search hosts, or type user@host:port and press Enter to connect")
            .icon(Icon::Search)
            .trailing("Ctrl+Shift+K")
            .id_salt("host-search")
            .show(ui);
        if self.focus_search {
            resp.request_focus();
            self.focus_search = false;
        }
        // Enter while typing: connect to the only match, or quick-connect to what was typed.
        if (resp.has_focus() || resp.lost_focus()) && enter && !self.search.trim().is_empty() {
            let matches: Vec<&Host> = vault.hosts.iter().filter(|h| h.matches(&self.search)).collect();
            action = Some(match matches.as_slice() {
                [only] => HostsAction::Connect(only.id),
                _ => HostsAction::QuickConnect(self.search.trim().to_owned()),
            });
        }
        ui.add_space(10.0);

        if !vault.groups.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if filter_chip(ui, None, "All", vault.hosts.len(), self.group.is_none()).clicked() {
                    self.group = None;
                }
                let mut groups: Vec<_> = vault.groups.iter().collect();
                groups.sort_by_key(|g| vault.group_path(g.id).to_lowercase());
                for g in groups {
                    let count = vault.hosts.iter().filter(|h| h.group == Some(g.id)).count();
                    if filter_chip(ui, Some(Icon::Folder), &vault.group_path(g.id), count, self.group == Some(g.id)).clicked() {
                        self.group = if self.group == Some(g.id) { None } else { Some(g.id) };
                    }
                }
            });
            ui.add_space(10.0);
        }

        if vault.hosts.is_empty() {
            empty_state(
                ui,
                Icon::Server,
                "No hosts yet",
                "Save a server with its address and login, or type user@host above and press Enter to connect right away.",
                "New host",
                || {
                    action = Some(HostsAction::New);
                },
            );
            return action;
        }
        let hosts: Vec<&Host> = vault.hosts.iter().filter(|h| h.matches(&self.search) && (self.group.is_none() || h.group == self.group)).collect();
        if hosts.is_empty() {
            ui.add_space(24.0);
            widgets::status(ui, widgets::Status::Info, "No saved host matches. Press Enter to connect to what you typed.");
            return action;
        }

        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card_grid(ui, hosts.len(), |ui, i, width| {
                let host = hosts[i];
                let name = host.display_name();
                let initials = theme::initials(&name);
                let target = host.target();
                let out = Card {
                    badge: Badge::Avatar { initials: &initials, color: theme::avatar_color(host.id) },
                    title: &name,
                    subtitle: &target,
                    mono: true,
                    tags: &host.tags,
                    selected: selected == Some(host.id),
                    connected: connected.contains(&host.id),
                }
                .show(ui, width, true);
                if out.connect.is_some_and(|c| c.clicked()) || out.card.double_clicked() {
                    action = Some(HostsAction::Connect(host.id));
                } else if out.card.clicked() {
                    action = Some(HostsAction::Edit(host.id));
                }
                let card = out.card.on_hover_text("Click to edit · double-click to connect · right-click for more");
                card.context_menu(|ui| {
                    if widgets::menu_item(ui, Icon::Connect, "Connect", None).clicked() {
                        action = Some(HostsAction::Connect(host.id));
                        ui.close();
                    }
                    if widgets::menu_item(ui, Icon::Edit, "Edit", None).clicked() {
                        action = Some(HostsAction::Edit(host.id));
                        ui.close();
                    }
                    if widgets::menu_item(ui, Icon::Copy, "Duplicate", None).clicked() {
                        action = Some(HostsAction::Duplicate(host.id));
                        ui.close();
                    }
                    ui.separator();
                    if widgets::menu_item(ui, Icon::Trash, "Delete…", None).clicked() {
                        action = Some(HostsAction::Delete(host.id));
                        ui.close();
                    }
                });
            });
        });
        action
    }
}

impl Default for HostsPage {
    fn default() -> Self {
        Self::new()
    }
}

/// A rounded filter chip with an optional icon and a count.
fn filter_chip(ui: &mut Ui, icon: Option<Icon>, label: &str, count: usize, selected: bool) -> egui::Response {
    let text = format!("{label}  {count}");
    let g = ui.painter().layout_no_wrap(text.clone(), theme::small_font(), TOKENS.text);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0 + icon_w, 28.0), Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(14);
    let (fill, fg) = if selected {
        (TOKENS.accent_soft, TOKENS.accent_text)
    } else if resp.hovered() {
        (TOKENS.bg_raised, TOKENS.text)
    } else {
        (TOKENS.bg_card, TOKENS.text_secondary)
    };
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(rect, radius, Stroke::new(1.0, if selected { TOKENS.accent_text } else { TOKENS.border_subtle }), StrokeKind::Inside);
    let mut x = rect.left() + 12.0;
    if let Some(icon) = icon {
        icons::paint(p, Rect::from_center_size(pos2(x + 7.0, rect.center().y), vec2(14.0, 14.0)), icon, fg);
        x += icon_w;
    }
    let g = p.layout_no_wrap(text.clone(), theme::small_font(), fg);
    p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, fg);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, &text));
    resp
}

/// A centred empty state with an icon, a title, a sentence and an optional action.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, body: &str, button: &str, on_click: impl FnOnce()) {
    ui.add_space(56.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(18), TOKENS.accent_soft);
        icons::paint(ui.painter(), r.shrink(18.0), icon, TOKENS.accent_text);
        ui.add_space(12.0);
        ui.label(RichText::new(title).font(theme::title_font()).color(TOKENS.text));
        ui.set_max_width(420.0);
        ui.label(RichText::new(body).color(TOKENS.text_muted));
        ui.add_space(12.0);
        if widgets::primary_icon_button(ui, Icon::Plus, button).clicked() {
            on_click();
        }
    });
}

/// Parse quick-connect input: `[ssh] [user@]host[:port] [-p port] [-l user]`.
pub fn parse_quick_connect(input: &str) -> Option<Host> {
    let mut words = input.split_whitespace().peekable();
    if words.peek() == Some(&"ssh") {
        words.next();
    }
    let mut host = Host::default();
    let mut target = None;
    while let Some(w) = words.next() {
        match w {
            "-p" => host.port = words.next()?.parse().ok()?,
            "-l" => host.username = words.next()?.to_owned(),
            w if w.starts_with('-') => return None,
            w => target = Some(w),
        }
    }
    let target = target?;
    let (user, rest) = match target.rsplit_once('@') {
        Some((u, r)) => (Some(u), r),
        None => (None, target),
    };
    if let Some(u) = user {
        host.username = u.to_owned();
    }
    // `[v6::addr]:port`, `host:port` or a bare host / IPv6 address.
    let (addr, port) = if let Some(inner) = rest.strip_prefix('[') {
        let (a, after) = inner.split_once(']')?;
        (a, after.strip_prefix(':'))
    } else if rest.matches(':').count() == 1 {
        let (a, p) = rest.split_once(':')?;
        (a, Some(p))
    } else {
        (rest, None)
    };
    if let Some(p) = port {
        host.port = p.parse().ok()?;
    }
    host.address = addr.to_owned();
    host.validate().is_empty().then_some(host)
}

/// One line of the known-hosts file.
pub struct KnownHostLine {
    pub line: usize,
    pub hosts: String,
    pub info: String,
}

pub fn read_known_hosts() -> Vec<KnownHostLine> {
    let Ok(text) = std::fs::read_to_string(sshrr_core::paths::known_hosts_file()) else { return Vec::new() };
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|(i, l)| {
            let mut parts = l.split_whitespace();
            let hosts = parts.next().unwrap_or_default().to_owned();
            let key = parts.collect::<Vec<_>>().join(" ");
            let info = sshrr_ssh::inspect_public_key(&key).unwrap_or_else(|e| e);
            KnownHostLine { line: i + 1, hosts, info }
        })
        .collect()
}

pub fn remove_known_host(line: usize) -> Result<(), String> {
    let path = sshrr_core::paths::known_hosts_file();
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let kept: Vec<&str> = text.lines().enumerate().filter(|(i, _)| i + 1 != line).map(|(_, l)| l).collect();
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    std::fs::write(path, out).map_err(|e| e.to_string())
}

pub fn known_hosts_ui(ui: &mut Ui) -> Option<String> {
    let mut message = None;
    crate::app::page_header(ui, "Known hosts", "Server keys you have trusted. sshrr checks every connection against them.");
    widgets::status(
        ui,
        widgets::Status::Info,
        &format!("Stored in {}. Keys in ~/.ssh/known_hosts are trusted too (read only).", sshrr_core::paths::known_hosts_file().display()),
    );
    ui.add_space(12.0);
    let lines = read_known_hosts();
    if lines.is_empty() {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            icons::icon(ui, Icon::Shield, 40.0, TOKENS.text_muted);
            ui.label(RichText::new("No trusted host keys yet").font(theme::title_font()).color(TOKENS.text));
            ui.label(RichText::new("A server's key is added here when you choose \"Trust and save\" on first connect.").color(TOKENS.text_muted));
        });
        return None;
    }
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for entry in lines.iter().rev() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(TOKENS.radius_md), TOKENS.bg_card);
            p.rect_stroke(rect, CornerRadius::same(TOKENS.radius_md), Stroke::new(1.0, TOKENS.border_subtle), StrokeKind::Inside);
            icons::paint(p, Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(20.0, 20.0)), Icon::Shield, TOKENS.good);
            p.text(pos2(rect.left() + 52.0, rect.top() + 18.0), Align2::LEFT_CENTER, &entry.hosts, theme::heading_font(), TOKENS.text);
            p.text(pos2(rect.left() + 52.0, rect.top() + 40.0), Align2::LEFT_CENTER, &entry.info, egui::FontId::monospace(12.0), TOKENS.text_muted);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 0.0))).layout(Layout::right_to_left(Align::Center)));
            if widgets::ghost_button(&mut child, Icon::Trash, "Forget").clicked() {
                message = Some(match remove_known_host(entry.line) {
                    Ok(()) => format!("Forgot the key of {}. You'll be asked to trust it again on next connect.", entry.hosts),
                    Err(e) => format!("Could not update known_hosts: {e}"),
                });
            }
            ui.add_space(8.0 - ui.spacing().item_spacing.y);
        }
    });
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_connect_understands_the_usual_forms() {
        let h = parse_quick_connect("root@10.0.0.2:2222").expect("parse");
        assert_eq!((h.username.as_str(), h.address.as_str(), h.port), ("root", "10.0.0.2", 2222));
        let h = parse_quick_connect("ssh -p 2200 admin@example.org").expect("parse");
        assert_eq!((h.username.as_str(), h.address.as_str(), h.port), ("admin", "example.org", 2200));
        let h = parse_quick_connect("[::1]:22").expect("parse");
        assert_eq!(h.address, "::1");
        let h = parse_quick_connect("fe80::1").expect("parse");
        assert_eq!(h.address, "fe80::1");
        assert!(parse_quick_connect("host:notaport").is_none());
        assert!(parse_quick_connect("ssh -X host").is_none(), "unknown options are refused, not ignored");
    }
}
