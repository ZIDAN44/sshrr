//! The keychain: keys, certificates and security keys, and the editor for one of them.

use std::path::PathBuf;

use egui::{Align, Layout, RichText, ScrollArea, Ui};
use sshrr_core::{Identity, IdentityKind, SecretKey, SecretStore, Vault};

use crate::editor::kind_icon;
use crate::icons::{self, Icon};
use crate::theme::{self, TOKENS};
use crate::widgets::{self, Field, Status};

pub struct IdentityEditor {
    pub draft: Identity,
    pub is_new: bool,
    /// Pasted or imported private key text. Empty means "keep what is stored".
    key_text: String,
    /// The file the key text came from, to offer keeping a reference instead of a copy.
    imported_from: Option<PathBuf>,
    keep_reference: bool,
    passphrase: String,
    passphrase_dirty: bool,
    show_passphrase: bool,
    has_stored_key: bool,
    pub errors: Vec<String>,
    check: Option<Result<String, String>>,
    /// Attach the identity to the host being edited once saved.
    pub attach_to_editor: bool,
}

pub enum IdentityAction {
    None,
    Save,
    Delete,
    Close,
}

impl IdentityEditor {
    pub fn new(kind: IdentityKind) -> Self {
        let label = match kind {
            IdentityKind::Key => "New key",
            IdentityKind::Certificate => "New certificate",
            IdentityKind::Fido2 => "New security key",
        };
        Self::from_identity(Identity { kind, label: label.into(), ..Identity::default() }, true, None)
    }

    pub fn edit(identity: &Identity, secrets: &SecretStore) -> Self {
        Self::from_identity(identity.clone(), false, Some(secrets))
    }

    fn from_identity(identity: Identity, is_new: bool, secrets: Option<&SecretStore>) -> Self {
        let has_stored_key = secrets.is_some_and(|s| s.has(SecretKey::IdentityPrivateKey(identity.id)));
        let passphrase = secrets.and_then(|s| s.get(SecretKey::IdentityPassphrase(identity.id))).unwrap_or_default();
        Self {
            keep_reference: identity.private_key_path.is_some(),
            imported_from: identity.private_key_path.clone(),
            draft: identity,
            is_new,
            key_text: String::new(),
            passphrase,
            passphrase_dirty: false,
            show_passphrase: false,
            has_stored_key,
            errors: Vec::new(),
            check: None,
            attach_to_editor: false,
        }
    }

    fn import(&mut self, title: &str, filter: Option<(&str, &[&str])>) -> Option<(PathBuf, String)> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(dir) = sshrr_core::paths::openssh_dir().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some((name, exts)) = filter {
            dialog = dialog.add_filter(name, exts).add_filter("All files", &["*"]);
        }
        let path = dialog.pick_file()?;
        match std::fs::read_to_string(&path) {
            Ok(text) => Some((path, text)),
            Err(e) => {
                self.errors = vec![format!("Could not read {}: {e}", path.display())];
                None
            }
        }
    }

    /// Validate and copy fields into the draft. Secrets are written by [`Self::save_secrets`].
    pub fn commit(&mut self) -> bool {
        self.errors.clear();
        if self.draft.label.trim().is_empty() {
            self.errors.push("Give the key a name.".into());
        }
        match self.draft.kind {
            IdentityKind::Fido2 => {
                if let Err(e) = sshrr_ssh::inspect_public_key(&self.draft.public_key) {
                    self.errors.push(format!("Public key: {e}"));
                }
            }
            IdentityKind::Key | IdentityKind::Certificate => {
                let has_key = !self.key_text.trim().is_empty() || self.has_stored_key || self.draft.private_key_path.is_some();
                if !has_key {
                    self.errors.push("Paste or import the private key.".into());
                }
                if !self.key_text.trim().is_empty() {
                    let pass = Some(self.passphrase.as_str()).filter(|p| !p.is_empty());
                    match sshrr_ssh::inspect_private_key(&self.key_text, pass) {
                        Ok((_, public)) => self.draft.public_key = public,
                        Err(e) if pass.is_none() && sshrr_ssh::key_is_encrypted(&self.key_text) => {
                            // Encrypted keys may be saved without the passphrase; it is asked at connect.
                            let _ = e;
                        }
                        Err(e) => self.errors.push(e),
                    }
                }
                if self.draft.kind == IdentityKind::Certificate
                    && let Err(e) = sshrr_ssh::inspect_certificate(&self.draft.certificate)
                {
                    self.errors.push(format!("Certificate: {e}"));
                }
                if !self.key_text.trim().is_empty() {
                    self.draft.private_key_path = if self.keep_reference { self.imported_from.clone() } else { None };
                }
            }
        }
        self.errors.is_empty()
    }

    pub fn save_secrets(&mut self, secrets: &SecretStore) -> Result<(), String> {
        let id = self.draft.id;
        if !self.key_text.trim().is_empty() {
            if self.draft.private_key_path.is_some() {
                secrets.delete(SecretKey::IdentityPrivateKey(id))?;
            } else {
                secrets.set(SecretKey::IdentityPrivateKey(id), &self.key_text)?;
            }
            self.has_stored_key = self.draft.private_key_path.is_none();
            self.key_text.clear();
        }
        if self.passphrase_dirty {
            secrets.set(SecretKey::IdentityPassphrase(id), &self.passphrase)?;
            self.passphrase_dirty = false;
        }
        Ok(())
    }

    pub fn ui(&mut self, ui: &mut Ui, secrets: &SecretStore) -> IdentityAction {
        let mut action = IdentityAction::None;
        ui.horizontal(|ui| {
            // Sentence case, like "New host"; "FIDO2" keeps its capitals.
            let noun = match self.draft.kind {
                IdentityKind::Fido2 => "FIDO2 key".to_owned(),
                kind => kind.label().to_lowercase(),
            };
            let title = if self.is_new { format!("New {noun}") } else { format!("Edit {noun}") };
            ui.label(RichText::new(title).font(theme::title_font()).color(TOKENS.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::icon_button(ui, Icon::Close, 16.0, "Close editor").clicked() {
                    action = IdentityAction::Close;
                }
            });
        });
        ui.add_space(8.0);
        ScrollArea::vertical().max_height(ui.available_height() - 56.0).auto_shrink([false, false]).show(ui, |ui| {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::card_heading(ui, "General");
                Field::new(&mut self.draft.label, "Name").id_salt("ident-label").show(ui);
                ui.add_space(2.0);
                widgets::section_label(ui, "Type");
                segmented_kind(ui, &mut self.draft.kind);
            });
            ui.add_space(10.0);
            match self.draft.kind {
                IdentityKind::Fido2 => self.fido_card(ui),
                IdentityKind::Key | IdentityKind::Certificate => self.key_card(ui, secrets),
            }
            for e in &self.errors {
                widgets::status(ui, Status::Critical, e);
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if !self.is_new && widgets::ghost_button(ui, Icon::Trash, "Delete").clicked() {
                action = IdentityAction::Delete;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_button(ui, "Save").clicked() {
                    action = IdentityAction::Save;
                }
            });
        });
        action
    }

    fn key_card(&mut self, ui: &mut Ui, secrets: &SecretStore) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::card_heading(ui, "Private key");
            if let Some(path) = &self.draft.private_key_path
                && self.key_text.is_empty()
            {
                widgets::status(ui, Status::Info, &format!("Read from {} at each connect.", path.display()));
            } else if self.has_stored_key && self.key_text.is_empty() {
                let where_ = if secrets.is_persistent() { "the system keychain" } else { "memory" };
                widgets::status(ui, Status::Good, &format!("Stored in {where_}. Paste or import a key to replace it."));
            }
            Field::new(&mut self.key_text, "-----BEGIN OPENSSH PRIVATE KEY-----").multiline(6).monospace().id_salt("ident-key").show(ui);
            ui.horizontal(|ui| {
                if widgets::secondary_icon_button(ui, Icon::Folder, "Import from file…").clicked()
                    && let Some((path, text)) = self.import("Choose a private key", None)
                {
                    self.key_text = text;
                    self.imported_from = Some(path);
                    self.check = None;
                }
                if !self.key_text.trim().is_empty() && widgets::secondary_icon_button(ui, Icon::Check, "Check").clicked() {
                    let pass = Some(self.passphrase.as_str()).filter(|p| !p.is_empty());
                    self.check = Some(sshrr_ssh::inspect_private_key(&self.key_text, pass).map(|(alg, _)| format!("OK: {alg} key")));
                }
            });
            if self.imported_from.is_some() && !self.key_text.is_empty() {
                ui.checkbox(&mut self.keep_reference, "Keep reading the file instead of storing a copy in the keychain");
            }
            if let Some(check) = &self.check {
                match check {
                    Ok(t) => widgets::status(ui, Status::Good, t),
                    Err(t) => widgets::status(ui, Status::Critical, t),
                }
            }
            let before = self.passphrase.clone();
            Field::new(&mut self.passphrase, "Passphrase (if the key has one)")
                .icon(Icon::Lock)
                .password(&mut self.show_passphrase)
                .id_salt("ident-pass")
                .show(ui);
            if before != self.passphrase {
                self.passphrase_dirty = true;
            }
        });
        if self.draft.kind == IdentityKind::Certificate {
            ui.add_space(10.0);
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::card_heading(ui, "Certificate");
                Field::new(&mut self.draft.certificate, "ssh-ed25519-cert-v01@openssh.com AAAA…")
                    .multiline(4)
                    .monospace()
                    .id_salt("ident-cert")
                    .show(ui);
                if widgets::secondary_icon_button(ui, Icon::Folder, "Import certificate…").clicked()
                    && let Some((_, text)) = self.import("Choose a certificate (*-cert.pub)", Some(("Certificates", &["pub"])))
                {
                    self.draft.certificate = text.trim().to_owned();
                }
                if !self.draft.certificate.trim().is_empty() {
                    match sshrr_ssh::inspect_certificate(&self.draft.certificate) {
                        Ok(info) => widgets::status(ui, Status::Good, &info),
                        Err(e) => widgets::status(ui, Status::Critical, &e),
                    }
                }
            });
        }
    }

    fn fido_card(&mut self, ui: &mut Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::card_heading(ui, "Security key (FIDO2)");
            widgets::banner(
                ui,
                Status::Info,
                "Signs through your SSH agent",
                "The private half of an sk-ed25519 or sk-ecdsa key never leaves the authenticator. sshrr signs through your SSH agent: \
                 add the key with `ssh-add ~/.ssh/id_ed25519_sk` (or `ssh-add -K` for resident keys), then paste or import its public key here. \
                 Touch the key when it blinks.",
            );
            ui.add_space(6.0);
            Field::new(&mut self.draft.public_key, "sk-ssh-ed25519@openssh.com AAAA…").multiline(3).monospace().id_salt("ident-fido").show(ui);
            if widgets::secondary_icon_button(ui, Icon::Folder, "Import public key…").clicked()
                && let Some((_, text)) = self.import("Choose the security key's .pub file", Some(("Public keys", &["pub"])))
            {
                self.draft.public_key = text.trim().to_owned();
            }
            if !self.draft.public_key.trim().is_empty() {
                match sshrr_ssh::inspect_public_key(&self.draft.public_key) {
                    Ok(info) => widgets::status(ui, Status::Good, &info),
                    Err(e) => widgets::status(ui, Status::Critical, &e),
                }
            }
        });
    }
}

/// The keychain page: a card per identity.
pub fn list_ui(ui: &mut Ui, vault: &Vault) -> Option<KeychainClick> {
    let mut click = None;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("Keychain").font(theme::display_font()).color(TOKENS.text));
            ui.label(RichText::new("Keys, certificates and security keys you can attach to hosts.").color(TOKENS.text_muted));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let resp = widgets::primary_icon_button(ui, Icon::Plus, "Add key");
            egui::Popup::menu(&resp).width(300.0).show(|ui| {
                for (kind, sub) in [
                    (IdentityKind::Key, "Private key file (OpenSSH, PEM, PuTTY)"),
                    (IdentityKind::Certificate, "Key plus a CA-signed certificate"),
                    (IdentityKind::Fido2, "Hardware security key, through the SSH agent"),
                ] {
                    if widgets::menu_item(ui, kind_icon(kind), kind.label(), Some(sub)).clicked() {
                        click = Some(KeychainClick::New(kind));
                        ui.close();
                    }
                }
            });
        });
    });
    ui.add_space(14.0);
    if vault.identities.is_empty() {
        crate::vault::empty_state(
            ui,
            Icon::Key,
            "No keys yet",
            "Add a private key, a certificate or a FIDO2 security key, then attach it to hosts in the host editor.",
            "Add key",
            || click = Some(KeychainClick::New(IdentityKind::Key)),
        );
        return click;
    }
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let idents: Vec<_> = vault.identities.iter().collect();
        crate::vault::card_grid(ui, idents.len(), |ui, i, width| {
            let ident = idents[i];
            let used = vault.hosts.iter().filter(|h| h.identity == Some(ident.id)).count();
            let source = match (&ident.private_key_path, ident.kind) {
                (_, IdentityKind::Fido2) => "via SSH agent".to_owned(),
                (Some(p), _) => p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                (None, _) => "in system keychain".to_owned(),
            };
            let subtitle = format!("{} · {source} · {used} host{}", ident.kind.label(), if used == 1 { "" } else { "s" });
            let card = crate::vault::Card {
                badge: crate::vault::Badge::Icon(kind_icon(ident.kind)),
                title: &ident.label,
                subtitle: &subtitle,
                mono: false,
                tags: &[],
                selected: false,
                connected: false,
            }
            .show(ui, width, false);
            if card.card.clicked() {
                click = Some(KeychainClick::Edit(ident.id));
            }
        });
    });
    click
}

/// Key / Certificate / FIDO2 as one segmented control.
fn segmented_kind(ui: &mut Ui, kind: &mut IdentityKind) {
    let kinds = [IdentityKind::Key, IdentityKind::Certificate, IdentityKind::Fido2];
    let w = (ui.available_width() / kinds.len() as f32).floor();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w * kinds.len() as f32, 36.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, egui::CornerRadius::same(TOKENS.radius_md), TOKENS.bg_field);
    for (i, k) in kinds.into_iter().enumerate() {
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(w * i as f32, 0.0), egui::vec2(w, 36.0)).shrink(3.0);
        let resp = ui.interact(r, ui.scope_id().with(("kind", i)), egui::Sense::click());
        let on = *kind == k;
        if on {
            ui.painter().rect_filled(r, egui::CornerRadius::same(TOKENS.radius_sm + 1), TOKENS.bg_selected);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, egui::CornerRadius::same(TOKENS.radius_sm + 1), TOKENS.bg_raised);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(
                r,
                egui::CornerRadius::same(TOKENS.radius_sm + 1),
                egui::Stroke::new(1.5, TOKENS.focus),
                egui::StrokeKind::Inside,
            );
        }
        let fg = if on { TOKENS.text } else { TOKENS.text_secondary };
        let g = ui.painter().layout_no_wrap(k.label().to_owned(), theme::body_font(), fg);
        let total = 16.0 + 6.0 + g.size().x;
        let x = r.center().x - total / 2.0;
        let icon_color = if on { TOKENS.accent_text } else { fg };
        icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(x + 8.0, r.center().y), egui::vec2(16.0, 16.0)), kind_icon(k), icon_color);
        ui.painter().galley(egui::pos2(x + 22.0, r.center().y - g.size().y / 2.0), g, fg);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, k.label()));
        if resp.clicked() {
            *kind = k;
        }
    }
}

pub enum KeychainClick {
    New(IdentityKind),
    Edit(uuid::Uuid),
}
