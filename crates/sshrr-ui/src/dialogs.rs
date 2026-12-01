//! Modal questions a connection asks: trust a host key, enter a password or passphrase, or
//! answer the server's keyboard-interactive prompts.

use egui::{Align, Color32, CornerRadius, Id, Layout, Margin, Modal, RichText, Stroke, TextEdit, Ui, vec2};
use sshrr_ssh::{HostKeyAnswer, HostKeyStatus, PromptAnswer, PromptKind};

use crate::icons::{self, Icon};
use crate::session::SessionTab;
use crate::theme::{self, TOKENS};
use crate::widgets::{self, Status};

/// A modal with the app's frame.
pub fn modal(id: impl std::hash::Hash + std::fmt::Debug) -> Modal {
    Modal::new(Id::unique(id)).backdrop_color(Color32::from_black_alpha(150)).frame(
        egui::Frame::new()
            .fill(TOKENS.bg_card)
            .stroke(Stroke::new(1.0, TOKENS.border_subtle))
            .corner_radius(CornerRadius::same(TOKENS.radius_lg))
            .inner_margin(Margin::same(24))
            .shadow(egui::Shadow { offset: [0, 16], blur: 40, spread: 0, color: Color32::from_black_alpha(160) }),
    )
}

/// Dialog title with an icon tile.
pub fn header(ui: &mut Ui, icon: Icon, color: Color32, title: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(10), color.gamma_multiply(0.18));
        icons::paint(ui.painter(), r.shrink(9.0), icon, color);
        ui.add_space(4.0);
        ui.label(RichText::new(title).font(theme::title_font()).color(TOKENS.text));
    });
    ui.add_space(10.0);
}

fn field(ui: &mut Ui, value: &mut String, hide: bool, name: &str) -> egui::Response {
    let resp = ui.add(
        TextEdit::singleline(value)
            .password(hide)
            .desired_width(f32::INFINITY)
            .margin(vec2(12.0, 10.0))
            .background_color(TOKENS.bg_field)
            .text_color(TOKENS.text),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
    resp
}

/// Show the host key question of `tab`, if it has one.
pub fn host_key(ctx: &egui::Context, tab: &mut SessionTab) {
    let mut take_focus = tab.wants_focus;
    let Some(q) = tab.host_key.as_ref() else { return };
    let changed = matches!(q.status, HostKeyStatus::Changed { .. });
    // Enter takes the highlighted default: trust a new key, but refuse a changed one.
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let mut answer = enter.then_some(if changed { HostKeyAnswer::Reject } else { HostKeyAnswer::AcceptAndSave });
    let target = if q.port == 22 { q.host.clone() } else { format!("[{}]:{}", q.host, q.port) };
    let response = modal(("host-key", tab.id)).show(ctx, |ui| {
        ui.set_width(520.0);
        if changed {
            header(ui, Icon::ShieldAlert, TOKENS.critical, "The server's identity changed");
            if let HostKeyStatus::Changed { file, line } = &q.status {
                widgets::banner(
                    ui,
                    Status::Critical,
                    "This could be an attack",
                    &format!(
                        "{target} presented a different {} key than the one recorded in {} (line {line}). Someone may be intercepting \
                         the connection, or the server was reinstalled. Continue only if you know why the key changed.",
                        q.algorithm,
                        file.display()
                    ),
                );
            }
        } else {
            header(ui, Icon::Shield, TOKENS.accent_text, "Trust this server?");
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "This is the first connection to {target}. Check that the fingerprint matches the server's before trusting it."
                    ))
                    .color(TOKENS.text_secondary),
                )
                .wrap(),
            );
        }
        ui.add_space(12.0);
        widgets::section_label(ui, &format!("{} fingerprint", q.algorithm));
        let mut fp = q.fingerprint.clone();
        let fp_resp = ui.add(
            TextEdit::singleline(&mut fp)
                .font(egui::FontId::monospace(13.5))
                .desired_width(f32::INFINITY)
                .margin(vec2(12.0, 10.0))
                .background_color(TOKENS.bg_field)
                .text_color(TOKENS.text),
        );
        fp_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, false, "Fingerprint"));
        widgets::hint(ui, "On the server: ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub");
        ui.add_space(16.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if changed {
                if widgets::danger_button(ui, "Replace key and connect").clicked() {
                    answer = Some(HostKeyAnswer::AcceptAndSave);
                }
                let cancel = widgets::primary_button(ui, "Cancel");
                if take_focus {
                    cancel.request_focus();
                    take_focus = false;
                }
                if cancel.clicked() {
                    answer = Some(HostKeyAnswer::Reject);
                }
            } else {
                let save = widgets::primary_icon_button(ui, Icon::Check, "Trust and save");
                if take_focus {
                    save.request_focus();
                    take_focus = false;
                }
                if save.clicked() {
                    answer = Some(HostKeyAnswer::AcceptAndSave);
                }
                if widgets::secondary_button(ui, "Connect once").clicked() {
                    answer = Some(HostKeyAnswer::AcceptOnce);
                }
                if widgets::secondary_button(ui, "Cancel").clicked() {
                    answer = Some(HostKeyAnswer::Reject);
                }
            }
            widgets::hint(ui, if changed { "Enter cancels" } else { "Enter trusts · Esc cancels" });
        });
    });
    if response.should_close() && answer.is_none() {
        answer = Some(HostKeyAnswer::Reject);
    }
    tab.wants_focus = take_focus;
    if let Some(a) = answer
        && let Some(q) = tab.host_key.take()
    {
        let _ = q.reply.send(a);
        tab.wants_focus = true;
    }
}

/// Show the open prompt of `tab`, if any.
pub fn prompt(ctx: &egui::Context, tab: &mut SessionTab) {
    let can_remember = tab.host_id.is_some() || tab.identity_id.is_some();
    let Some(open) = tab.prompt.as_mut() else { return };
    // Read Enter before any text field handles it: the field gives up focus on Enter, and
    // `lost_focus` only shows a frame later, when Enter is no longer pressed.
    let mut submit = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let mut cancel = false;
    let crate::session::OpenPrompt { question: q, values, remember, reveal } = open;
    let response = modal(("prompt", tab.id)).show(ctx, |ui| {
        ui.set_width(440.0);
        let icon = match q.kind {
            PromptKind::Password => Icon::Lock,
            PromptKind::Passphrase => Icon::Key,
            PromptKind::KeyboardInteractive => Icon::Info,
        };
        header(ui, icon, TOKENS.accent_text, &q.title);
        if !q.instructions.trim().is_empty() {
            ui.add(egui::Label::new(RichText::new(q.instructions.trim()).color(TOKENS.text_secondary)).wrap());
            ui.add_space(6.0);
        }
        if let Some(e) = &q.error {
            widgets::status(ui, Status::Critical, e);
            ui.add_space(4.0);
        }
        for (i, f) in q.fields.iter().enumerate() {
            let label = if f.label.is_empty() { "Answer" } else { f.label.as_str() };
            widgets::section_label(ui, label.trim_end_matches(':'));
            let Some(value) = values.get_mut(i) else { continue };
            let resp = field(ui, value, !f.echo && !*reveal, label);
            // Focus the first field once, when the dialog opens.
            if i == 0 && ui.ctx().memory(|m| m.focused().is_none()) && value.is_empty() {
                resp.request_focus();
            }
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            if q.fields.iter().any(|f| !f.echo) {
                ui.checkbox(reveal, "Show");
            }
            if can_remember && matches!(q.kind, PromptKind::Password | PromptKind::Passphrase) {
                let what = if q.kind == PromptKind::Password { "password" } else { "passphrase" };
                ui.checkbox(remember, format!("Remember {what} in system keychain"));
            }
        });
        ui.add_space(14.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::primary_button(ui, "Continue").clicked() {
                submit = true;
            }
            if widgets::secondary_button(ui, "Cancel").clicked() {
                cancel = true;
            }
            widgets::hint(ui, "Enter to continue · Esc to cancel");
        });
    });
    if response.should_close() && !submit {
        cancel = true;
    }
    if submit || cancel {
        if let Some(open) = tab.prompt.take() {
            let answer = (submit && !cancel).then_some(PromptAnswer { values: open.values, remember: open.remember });
            let _ = open.question.reply.send(answer);
        }
        tab.wants_focus = true;
    }
}
