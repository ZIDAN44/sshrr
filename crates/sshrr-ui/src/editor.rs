//! The host editor panel: Address, General, SSH and Credentials cards.

use egui::{Align, Layout, RichText, ScrollArea, Ui, pos2};
use sshrr_core::{Backspace, Host, IdentityKind, SecretKey, SecretStore, Vault};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::theme::{self, TOKENS};
use crate::widgets::{self, Field, Status};

pub struct HostEditor {
    pub draft: Host,
    pub is_new: bool,
    password: String,
    /// The password field was edited (so saving must write it).
    password_dirty: bool,
    show_password: bool,
    group_text: String,
    tag_text: String,
    port_text: String,
    keepalive_text: String,
    pub errors: Vec<String>,
    /// The address field took focus once (new hosts start there).
    focused_once: bool,
}

pub enum EditorAction {
    None,
    Save,
    SaveAndConnect,
    Delete,
    Close,
    /// Open the keychain editor to create an identity of this kind, then attach it.
    NewIdentity(IdentityKind),
}

impl HostEditor {
    pub fn new_host() -> Self {
        Self::from_host(Host::default(), true, &Vault::default(), None)
    }

    pub fn edit(host: &Host, vault: &Vault, secrets: &SecretStore) -> Self {
        Self::from_host(host.clone(), false, vault, Some(secrets))
    }

    fn from_host(host: Host, is_new: bool, vault: &Vault, secrets: Option<&SecretStore>) -> Self {
        let password = secrets.and_then(|s| s.get(SecretKey::HostPassword(host.id))).unwrap_or_default();
        Self {
            group_text: host.group.map(|g| vault.group(g).map(|g| g.name.clone()).unwrap_or_default()).unwrap_or_default(),
            port_text: host.port.to_string(),
            keepalive_text: host.keepalive_secs.to_string(),
            draft: host,
            is_new,
            password,
            password_dirty: false,
            show_password: false,
            tag_text: String::new(),
            errors: Vec::new(),
            focused_once: false,
        }
    }

    /// Copy the text fields into the draft and check it. Returns false when it can't be saved.
    pub fn commit(&mut self, vault: &mut Vault) -> bool {
        self.errors.clear();
        match self.port_text.trim().parse::<u16>() {
            Ok(p) if p > 0 => self.draft.port = p,
            _ => self.errors.push("The port must be a number between 1 and 65535.".into()),
        }
        match self.keepalive_text.trim().parse::<u32>() {
            Ok(k) => self.draft.keepalive_secs = k,
            Err(_) if self.keepalive_text.trim().is_empty() => self.draft.keepalive_secs = 0,
            Err(_) => self.errors.push("Keep-alive must be a whole number of seconds.".into()),
        }
        self.add_pending_tag();
        self.draft.address = self.draft.address.trim().to_owned();
        self.draft.username = self.draft.username.trim().to_owned();
        let group = self.group_text.trim();
        self.draft.group = if group.is_empty() {
            None
        } else if self.draft.group.and_then(|g| vault.group(g)).is_some_and(|g| g.name == group) {
            self.draft.group
        } else {
            Some(vault.group_named(group))
        };
        self.errors.extend(self.draft.validate().into_iter().map(str::to_owned));
        self.errors.is_empty()
    }

    /// Store or clear the password if the user changed it.
    pub fn save_password(&mut self, secrets: &SecretStore) -> Result<(), String> {
        if !self.password_dirty {
            return Ok(());
        }
        self.password_dirty = false;
        secrets.set(SecretKey::HostPassword(self.draft.id), &self.password)
    }

    fn add_pending_tag(&mut self) {
        for tag in self.tag_text.split(',') {
            let tag = tag.trim();
            if !tag.is_empty() && !self.draft.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                self.draft.tags.push(tag.to_owned());
            }
        }
        self.tag_text.clear();
    }

    pub fn attach_identity(&mut self, id: Uuid) {
        self.draft.identity = Some(id);
    }

    pub fn ui(&mut self, ui: &mut Ui, vault: &Vault, secrets: &SecretStore) -> EditorAction {
        let mut action = EditorAction::None;
        ui.horizontal(|ui| {
            let title = if self.is_new { "New host" } else { "Edit host" };
            ui.label(RichText::new(title).font(theme::title_font()).color(TOKENS.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::icon_button(ui, Icon::Close, 16.0, "Close editor").clicked() {
                    action = EditorAction::Close;
                }
            });
        });
        ui.add_space(10.0);

        let bottom_bar_height = 60.0;
        ScrollArea::vertical().max_height(ui.available_height() - bottom_bar_height).auto_shrink([false, false]).show(ui, |ui| {
            self.address_card(ui);
            ui.add_space(12.0);
            self.general_card(ui, vault);
            ui.add_space(12.0);
            if let Some(a) = self.ssh_card(ui, vault, secrets) {
                action = a;
            }
            ui.add_space(12.0);
            self.advanced_card(ui);
            if !self.errors.is_empty() {
                ui.add_space(10.0);
                for e in &self.errors {
                    widgets::status(ui, Status::Critical, e);
                }
            }
        });

        // Bottom bar.
        let r = ui.cursor();
        ui.painter().line_segment(
            [pos2(r.left() - 18.0, r.top() + 6.0), pos2(r.right() + 18.0, r.top() + 6.0)],
            egui::Stroke::new(1.0, TOKENS.border_subtle),
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if !self.is_new && widgets::ghost_button(ui, Icon::Trash, "Delete").clicked() {
                action = EditorAction::Delete;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_icon_button(ui, Icon::Connect, "Connect").on_hover_text("Save and open a terminal").clicked() {
                    action = EditorAction::SaveAndConnect;
                }
                if widgets::secondary_button(ui, "Save").clicked() {
                    action = EditorAction::Save;
                }
            });
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().memory(|m| m.focused().is_some()) {
            action = EditorAction::Close;
        }
        action
    }

    fn address_card(&mut self, ui: &mut Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::card_heading(ui, "Address");
            ui.horizontal(|ui| {
                let name = if self.draft.label.trim().is_empty() { self.draft.address.clone() } else { self.draft.label.clone() };
                let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                if name.trim().is_empty() {
                    ui.painter().rect_filled(r, egui::CornerRadius::same(10), TOKENS.accent_soft);
                    icons::paint(ui.painter(), r.shrink(10.0), Icon::Server, TOKENS.accent_text);
                } else {
                    icons::avatar(ui.painter(), r, &theme::initials(&name), theme::avatar_color(self.draft.id));
                }
                let resp = Field::new(&mut self.draft.address, "IP or Hostname").id_salt("host-address").show(ui);
                if self.is_new && !self.focused_once {
                    resp.request_focus();
                    self.focused_once = true;
                }
            });
        });
    }

    fn general_card(&mut self, ui: &mut Ui, vault: &Vault) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::card_heading(ui, "General");
            Field::new(&mut self.draft.label, "Label").id_salt("host-label").show(ui);
            self.group_field(ui, vault);

            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let tag_resp = Field::new(&mut self.tag_text, "Tags").icon(Icon::Tag).trailing("Enter to add").id_salt("host-tags").show(ui);
            if (tag_resp.lost_focus() && !self.tag_text.trim().is_empty()) || self.tag_text.contains(',') {
                self.add_pending_tag();
                if enter {
                    tag_resp.request_focus();
                }
            }
            if !self.draft.tags.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    let mut remove = None;
                    for (i, tag) in self.draft.tags.iter().enumerate() {
                        if widgets::chip(ui, tag, &format!("Remove tag {tag}")) {
                            remove = Some(i);
                        }
                    }
                    if let Some(i) = remove {
                        self.draft.tags.remove(i);
                    }
                });
            }

            let current = self.draft.backspace;
            let mut chosen = None;
            widgets::select_row(ui, Icon::Backspace, "Backspace", current.label(), |ui| {
                for (b, title, sub) in [
                    (Backspace::Default, "Default", "Sends DEL (0x7f), what modern systems expect"),
                    (Backspace::CtrlH, "Ctrl+H", "Sends BS (0x08), for older systems"),
                ] {
                    let icon = if current == b { Icon::Check } else { Icon::Backspace };
                    if widgets::menu_item(ui, icon, title, Some(sub)).clicked() {
                        chosen = Some(b);
                        ui.close();
                    }
                }
            });
            if let Some(b) = chosen {
                self.draft.backspace = b;
            }
        });
    }

    /// Parent Group: free text plus suggestions while the field has focus.
    fn group_field(&mut self, ui: &mut Ui, vault: &Vault) {
        let resp = Field::new(&mut self.group_text, "Parent Group").icon(Icon::Folder).id_salt("host-group").show(ui);
        if vault.groups.is_empty() || !resp.has_focus() {
            return;
        }
        let filter = self.group_text.trim().to_lowercase();
        let mut matching: Vec<(Uuid, String)> = vault
            .groups
            .iter()
            .map(|g| (g.id, vault.group_path(g.id)))
            .filter(|(_, p)| p.to_lowercase().contains(&filter) && p.to_lowercase() != filter)
            .collect();
        matching.sort_by_key(|g| g.1.to_lowercase());
        if matching.is_empty() {
            return;
        }
        // Drawn only while the field is focused, so it never lingers over other fields.
        egui::Area::new(resp.id.with("group-suggestions"))
            .order(egui::Order::Foreground)
            .fixed_pos(resp.rect.left_bottom() + egui::vec2(-36.0, 8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).fill(TOKENS.bg_raised).show(ui, |ui| {
                    ui.set_width(resp.rect.width() + 36.0);
                    for (id, path) in &matching {
                        let item = widgets::menu_item(ui, Icon::Folder, path, None);
                        // Act on press: a click would first take focus from the field and hide the list.
                        if item.is_pointer_button_down_on() || item.clicked() {
                            self.draft.group = Some(*id);
                            self.group_text = vault.group(*id).map(|g| g.name.clone()).unwrap_or_default();
                            ui.ctx().memory_mut(|m| m.surrender_focus(resp.id));
                        }
                    }
                });
            });
    }

    fn ssh_card(&mut self, ui: &mut Ui, vault: &Vault, secrets: &SecretStore) -> Option<EditorAction> {
        let mut action = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("SSH on").font(theme::heading_font()).color(TOKENS.text));
                let port = egui::TextEdit::singleline(&mut self.port_text)
                    .desired_width(64.0)
                    .hint_text("22")
                    .margin(egui::vec2(12.0, 9.0))
                    .background_color(TOKENS.bg_field)
                    .align(egui::Align2::CENTER_CENTER);
                let r = ui.add(port);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "SSH port"));
                ui.label(RichText::new("port").font(theme::heading_font()).color(TOKENS.text));
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            widgets::card_heading(ui, "Credentials");
            Field::new(&mut self.draft.username, "Username").icon(Icon::User).id_salt("host-user").show(ui);
            let before = self.password.clone();
            Field::new(&mut self.password, "Password").icon(Icon::Lock).password(&mut self.show_password).id_salt("host-password").show(ui);
            if before != self.password {
                self.password_dirty = true;
            }
            if !secrets.is_persistent() {
                widgets::status(ui, Status::Warning, "No system keychain: passwords last until sshrr closes.");
            }
            ui.add_space(2.0);
            match self.draft.identity.and_then(|id| vault.identity(id)) {
                Some(ident) => {
                    egui::Frame::new()
                        .fill(TOKENS.bg_field)
                        .corner_radius(egui::CornerRadius::same(TOKENS.radius_md))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                icons::icon(ui, kind_icon(ident.kind), 16.0, TOKENS.accent_text);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&ident.label).color(TOKENS.text));
                                    ui.label(RichText::new(ident.kind.label()).font(theme::small_font()).color(TOKENS.text_muted));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icons::icon_button(ui, Icon::Close, 14.0, "Detach key").clicked() {
                                        self.draft.identity = None;
                                    }
                                });
                            });
                        });
                }
                None => {
                    let resp = widgets::ghost_button(ui, Icon::Plus, "Key, Certificate, FIDO2");
                    egui::Popup::menu(&resp).width(320.0).show(|ui| {
                        for kind in [IdentityKind::Key, IdentityKind::Certificate, IdentityKind::Fido2] {
                            let subtitle = match kind {
                                IdentityKind::Key => "Private key file (OpenSSH, PEM, PuTTY)",
                                IdentityKind::Certificate => "Key plus a CA-signed certificate",
                                IdentityKind::Fido2 => "Hardware security key, through the SSH agent",
                            };
                            if widgets::menu_item(ui, kind_icon(kind), &format!("New {}…", kind.label().to_lowercase()), Some(subtitle)).clicked() {
                                action = Some(EditorAction::NewIdentity(kind));
                                ui.close();
                            }
                            for ident in vault.identities.iter().filter(|i| i.kind == kind) {
                                if widgets::menu_item(ui, Icon::ChevronRight, &ident.label, None).clicked() {
                                    self.draft.identity = Some(ident.id);
                                    ui.close();
                                }
                            }
                            if kind != IdentityKind::Fido2 {
                                ui.separator();
                            }
                        }
                    });
                }
            }
            ui.checkbox(&mut self.draft.use_agent, "Also try keys from the SSH agent");
        });
        action
    }

    fn advanced_card(&mut self, ui: &mut Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new("Advanced").font(theme::heading_font()).color(TOKENS.text)).default_open(false).show(
                ui,
                |ui| {
                    ui.add_space(4.0);
                    widgets::section_label(ui, "Terminal type");
                    Field::new(&mut self.draft.term_type, "xterm-256color").id_salt("host-term").show(ui);
                    widgets::section_label(ui, "Startup command");
                    Field::new(&mut self.draft.startup_command, "Run after login, e.g. tmux attach || tmux").id_salt("host-startup").show(ui);
                    widgets::section_label(ui, "Keep-alive");
                    Field::new(&mut self.keepalive_text, "30").trailing("seconds, 0 = off").id_salt("host-keepalive").show(ui);
                },
            );
        });
    }
}

pub fn kind_icon(kind: IdentityKind) -> Icon {
    match kind {
        IdentityKind::Key => Icon::Key,
        IdentityKind::Certificate => Icon::Certificate,
        IdentityKind::Fido2 => Icon::SecurityKey,
    }
}
