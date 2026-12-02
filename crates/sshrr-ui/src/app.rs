//! The application: the top bar, vault pages, session tabs and the glue between them.

use std::time::{Duration, Instant};

use egui::{Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use sshrr_core::{Host, SecretKey, SecretStore, Store};
use uuid::Uuid;

use crate::dialogs;
use crate::editor::{EditorAction, HostEditor};
use crate::icons::{self, Icon};
use crate::keychain::{self, IdentityAction, IdentityEditor, KeychainClick};
use crate::session::{SessionTab, State, Target, spec_for_host};
use crate::settings::Settings;
use crate::terminal_view;
use crate::theme::{self, TOKENS};
use crate::updates::{self, UpdateAction};
use crate::vault::{self, HostsAction, HostsPage};
use crate::widgets::{self, Status};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Hosts,
    Keychain,
    KnownHosts,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Active {
    Vault,
    Tab(u64),
}

struct Toast {
    text: String,
    kind: Status,
    at: Instant,
}

enum Confirm {
    DeleteHost(Uuid),
    DeleteIdentity(Uuid),
    CloseTab(u64),
    /// Install the downloaded update and start again, closing open connections.
    Restart,
}

/// Startup options (the defaults are what the desktop app uses).
#[derive(Debug, Clone)]
pub struct AppOptions {
    /// Keep secrets in memory instead of the OS keychain (tests).
    pub memory_secrets: bool,
    /// Where to look for new releases; `None` turns the updater off (tests).
    pub update_feed: Option<sshrr_update::Feed>,
}

impl Default for AppOptions {
    fn default() -> Self {
        Self { memory_secrets: false, update_feed: Some(sshrr_update::Feed::current()) }
    }
}

pub struct SshrrApp {
    store: Store,
    secrets: SecretStore,
    settings: Settings,
    runtime: tokio::runtime::Runtime,
    tabs: Vec<SessionTab>,
    active: Active,
    next_tab: u64,
    page: Page,
    hosts_page: HostsPage,
    host_editor: Option<HostEditor>,
    identity_editor: Option<IdentityEditor>,
    toasts: Vec<Toast>,
    confirm: Option<Confirm>,
    updater: Option<sshrr_update::Updater>,
}

impl SshrrApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_options(cc, AppOptions::default())
    }

    pub fn with_options(cc: &eframe::CreationContext<'_>, options: AppOptions) -> Self {
        crate::fonts::install(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let (store, startup_error) = match Store::open_default() {
            Ok(s) => (s, None),
            Err(e) => {
                // Don't overwrite a vault we could not read: work on an empty copy elsewhere.
                let backup = sshrr_core::paths::config_dir().join("vault.unreadable.json");
                (
                    Store::open(&backup).unwrap_or_else(|_| Store::open(std::env::temp_dir().join("sshrr-vault.json")).expect("temp vault")),
                    Some(e.to_string()),
                )
            }
        };
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("sshrr-net").enable_all().build().expect("tokio runtime");
        let secrets = if options.memory_secrets { SecretStore::memory() } else { SecretStore::open() };
        let settings = Settings::load();
        let updater = options.update_feed.map(|feed| {
            let config = sshrr_update::Config { feed, ..sshrr_update::Config::for_app(settings.check_updates, settings.prerelease_updates) };
            let ctx = cc.egui_ctx.clone();
            sshrr_update::Updater::start(config, move || ctx.request_repaint())
        });
        let mut app = Self {
            store,
            secrets,
            settings,
            runtime,
            tabs: Vec::new(),
            active: Active::Vault,
            next_tab: 1,
            page: Page::Hosts,
            hosts_page: HostsPage::new(),
            host_editor: None,
            identity_editor: None,
            toasts: Vec::new(),
            confirm: None,
            updater,
        };
        if let Some(e) = startup_error {
            app.toast(format!("Could not open the vault: {e}. Changes are saved to a separate file."), Status::Critical);
        }
        if let Some(reason) = app.secrets.fallback_reason() {
            app.toast(format!("System keychain unavailable ({reason}); passwords are kept in memory only."), Status::Warning);
        }
        match app.updater.as_ref().and_then(sshrr_update::Updater::outcome) {
            Some(sshrr_update::Outcome::Updated(v)) => app.toast(format!("Updated to sshrr {v}."), Status::Good),
            Some(sshrr_update::Outcome::NotInstalled { version, log }) => {
                app.toast(format!("The update to sshrr {version} didn't install. Details: {}", log.display()), Status::Warning);
            }
            None => {}
        }
        app
    }

    /// For UI tests: each tab's title, state and visible terminal text.
    #[doc(hidden)]
    pub fn test_tabs(&self) -> Vec<(String, String, String)> {
        self.tabs
            .iter()
            .map(|t| {
                let state = match &t.state {
                    State::Connecting(s) => format!("connecting: {s}"),
                    State::Connected => "connected".to_owned(),
                    State::Closed { error, exit_status, cancelled } => format!("closed: {error:?} {exit_status:?} cancelled={cancelled}"),
                };
                let text = t.terminal.lock().map(|term| {
                    let screen = term.screen();
                    (0..screen.rows).map(|r| screen.row_text(r)).collect::<Vec<_>>().join("\n")
                });
                (t.title(), state, text.unwrap_or_default())
            })
            .collect()
    }

    /// For UI tests: the hosts in the vault.
    #[doc(hidden)]
    pub fn test_hosts(&self) -> Vec<Host> {
        self.store.vault.hosts.clone()
    }

    fn toast(&mut self, text: impl Into<String>, kind: Status) {
        self.toasts.push(Toast { text: text.into(), kind, at: Instant::now() });
    }

    fn save_vault(&mut self) {
        if let Err(e) = self.store.save() {
            self.toast(format!("Could not save: {e}"), Status::Critical);
        }
    }

    fn open_tab(&mut self, ctx: &egui::Context, target: Target) {
        let id = self.next_tab;
        self.next_tab += 1;
        self.tabs.push(SessionTab::open(id, target, self.runtime.handle(), ctx));
        self.active = Active::Tab(id);
    }

    fn connect_host(&mut self, ctx: &egui::Context, host_id: Uuid) {
        let Some(host) = self.store.vault.host(host_id).cloned() else { return };
        match spec_for_host(&host, &self.store.vault, &self.secrets) {
            Ok((spec, pty)) => {
                self.open_tab(ctx, Target { name: host.display_name(), host_id: Some(host.id), identity_id: host.identity, spec, pty });
            }
            Err(e) => self.toast(e, Status::Critical),
        }
    }

    fn quick_connect(&mut self, ctx: &egui::Context, input: &str) {
        let Some(host) = vault::parse_quick_connect(input) else {
            self.toast(format!("\"{input}\" is not a host. Use user@host, user@host:port or ssh -p port user@host."), Status::Warning);
            return;
        };
        match spec_for_host(&host, &self.store.vault, &self.secrets) {
            Ok((spec, pty)) => {
                self.open_tab(ctx, Target { name: host.target(), host_id: None, identity_id: None, spec, pty });
                self.hosts_page.search.clear();
            }
            Err(e) => self.toast(e, Status::Critical),
        }
    }

    fn reconnect(&mut self, ctx: &egui::Context, tab_id: u64) {
        let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) else { return };
        // Rebuild the spec from the vault so edits (new password, key) take effect.
        let spec =
            self.tabs[index].host_id.and_then(|hid| self.store.vault.host(hid).cloned()).map(|h| spec_for_host(&h, &self.store.vault, &self.secrets));
        let spec = match spec {
            Some(Ok((spec, _))) => Some(spec),
            Some(Err(e)) => {
                self.toast(e, Status::Critical);
                return;
            }
            None => None,
        };
        self.tabs[index].reconnect(self.runtime.handle(), ctx, spec);
    }

    fn close_tab(&mut self, tab_id: u64) {
        if let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) {
            let tab = self.tabs.remove(index);
            tab.close();
            if self.active == Active::Tab(tab_id) {
                self.active = match self.tabs.get(index.min(self.tabs.len().saturating_sub(1))) {
                    Some(t) => Active::Tab(t.id),
                    None => Active::Vault,
                };
            }
        }
    }

    fn request_close_tab(&mut self, tab_id: u64) {
        let live = self.tabs.iter().find(|t| t.id == tab_id).is_some_and(|t| t.state == State::Connected);
        if live && self.settings.confirm_close {
            self.confirm = Some(Confirm::CloseTab(tab_id));
        } else {
            self.close_tab(tab_id);
        }
    }

    fn activate(&mut self, a: Active) {
        self.active = a;
        if let Active::Tab(id) = a
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == id)
        {
            t.wants_focus = true;
        }
    }

    // ----- frame -------------------------------------------------------------------------

    fn poll_sessions(&mut self, ctx: &egui::Context) {
        let mut notes = Vec::new();
        for tab in &mut self.tabs {
            notes.extend(tab.poll(&self.secrets));
            if let Some(text) = tab.clipboard.take() {
                ctx.copy_text(text);
            }
        }
        for n in notes {
            self.toast(n, Status::Good);
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        let (cycle, new_host, find) = ui.input_mut(|i| {
            let back = i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab);
            let fwd = i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab);
            let cycle = if back {
                Some(-1)
            } else if fwd {
                Some(1)
            } else {
                None
            };
            // App shortcuts use Ctrl+Shift so plain Ctrl keys still reach the terminal.
            let new_host = i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::N);
            let find = i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::K);
            (cycle, new_host, find)
        });
        if let Some(step) = cycle {
            let mut order = vec![Active::Vault];
            order.extend(self.tabs.iter().map(|t| Active::Tab(t.id)));
            let pos = order.iter().position(|a| *a == self.active).unwrap_or(0) as i64;
            let next = order[(pos + step).rem_euclid(order.len() as i64) as usize];
            self.activate(next);
        }
        if new_host {
            self.active = Active::Vault;
            self.page = Page::Hosts;
            self.identity_editor = None;
            self.host_editor = Some(HostEditor::new_host());
        }
        if find {
            self.active = Active::Vault;
            self.page = Page::Hosts;
            self.hosts_page.focus_search = true;
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let mut select = None;
        let mut close = None;
        let mut quick = false;
        egui::Panel::top("tabs")
            .exact_size(46.0)
            .frame(egui::Frame::new().fill(TOKENS.bg_sidebar).inner_margin(Margin { left: 12, right: 12, top: 6, bottom: 6 }))
            .show(ui, |ui| {
                let bar = ui.max_rect();
                ui.painter().line_segment(
                    [pos2(bar.left() - 12.0, bar.bottom() + 6.0), pos2(bar.right() + 12.0, bar.bottom() + 6.0)],
                    Stroke::new(1.0, TOKENS.border_subtle),
                );
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (mark, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                    icons::app_mark(ui.painter(), mark);
                    ui.add_space(8.0);
                    if tab_button(ui, TabLook::vault(self.active == Active::Vault)).0.clicked() {
                        select = Some(Active::Vault);
                    }
                    for tab in &self.tabs {
                        let look = TabLook::session(tab, self.active == Active::Tab(tab.id));
                        let (resp, closed) = tab_button(ui, look);
                        if resp.clicked() {
                            select = Some(Active::Tab(tab.id));
                        }
                        if closed || resp.middle_clicked() {
                            close = Some(tab.id);
                        }
                    }
                    if icons::icon_button(ui, Icon::Plus, 16.0, "New connection (Ctrl+Shift+K)").clicked() {
                        quick = true;
                    }
                });
            });
        if let Some(a) = select {
            self.activate(a);
        }
        if let Some(id) = close {
            self.request_close_tab(id);
        }
        if quick {
            self.active = Active::Vault;
            self.page = Page::Hosts;
            self.hosts_page.focus_search = true;
        }
    }

    fn nav(&mut self, ui: &mut Ui) {
        let counts = [
            (Page::Hosts, Icon::Server, "Hosts", Some(self.store.vault.hosts.len())),
            (Page::Keychain, Icon::Key, "Keychain", Some(self.store.vault.identities.len())),
            (Page::KnownHosts, Icon::Shield, "Known hosts", None),
            (Page::Settings, Icon::Settings, "Settings", None),
        ];
        egui::Panel::left("nav")
            .exact_size(220.0)
            .frame(egui::Frame::new().fill(TOKENS.bg_sidebar).inner_margin(Margin { left: 12, right: 12, top: 18, bottom: 14 }))
            .show(ui, |ui| {
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [pos2(r.right() + 12.0, r.top() - 18.0), pos2(r.right() + 12.0, r.bottom() + 14.0)],
                    Stroke::new(1.0, TOKENS.border_subtle),
                );
                widgets::section_label(ui, "Vault");
                ui.add_space(2.0);
                for (page, icon, label, count) in counts {
                    if nav_button(ui, icon, label, count, self.page == page).clicked() {
                        self.page = page;
                    }
                }
                if !self.tabs.is_empty() {
                    ui.add_space(18.0);
                    widgets::section_label(ui, "Open sessions");
                    ui.add_space(2.0);
                    let mut go = None;
                    for t in &self.tabs {
                        let (_, label) = state_words(&t.state);
                        let name = format!("{}  ·  {label}", t.title());
                        if nav_button(ui, Icon::Terminal, &name, None, false).clicked() {
                            go = Some(t.id);
                        }
                    }
                    if let Some(id) = go {
                        self.activate(Active::Tab(id));
                    }
                }
                // Pinned to the bottom of the sidebar, an update above the keychain line.
                let update = self.updater.as_ref().and_then(|u| updates::sidebar_label(&u.status()));
                if let Some(label) = update {
                    let row = Rect::from_min_max(pos2(r.left(), r.bottom() - 64.0), pos2(r.right(), r.bottom() - 28.0));
                    let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| nav_button(ui, Icon::Download, &label, None, false)).inner;
                    if resp.clicked() {
                        self.page = Page::Settings;
                    }
                }
                let (kind, text) = match self.secrets.fallback_reason() {
                    None => (Status::Good, "Secrets in system keychain"),
                    Some(_) => (Status::Warning, "Secrets in memory only"),
                };
                let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 22.0), r.right_bottom());
                ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| widgets::status(ui, kind, text));
            });
    }

    fn vault_view(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.nav(ui);
        if self.host_editor.is_some() || self.identity_editor.is_some() {
            egui::Panel::right("editor")
                .exact_size(420.0)
                .frame(egui::Frame::new().fill(TOKENS.bg_window).inner_margin(Margin { left: 18, right: 18, top: 18, bottom: 14 }))
                .show(ui, |ui| {
                    let r = ui.max_rect();
                    ui.painter().line_segment(
                        [pos2(r.left() - 18.0, r.top() - 18.0), pos2(r.left() - 18.0, r.bottom() + 14.0)],
                        Stroke::new(1.0, TOKENS.border_subtle),
                    );
                    if self.identity_editor.is_some() {
                        self.identity_editor_ui(ui);
                    } else {
                        self.host_editor_ui(ui, &ctx);
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(TOKENS.bg_window).inner_margin(Margin { left: 28, right: 28, top: 22, bottom: 16 }))
            .show(ui, |ui| match self.page {
                Page::Hosts => {
                    let selected = self.host_editor.as_ref().filter(|e| !e.is_new).map(|e| e.draft.id);
                    let live: Vec<Uuid> = self.tabs.iter().filter(|t| t.state == State::Connected).filter_map(|t| t.host_id).collect();
                    if let Some(action) = self.hosts_page.ui(ui, &self.store.vault, selected, &live) {
                        self.hosts_action(&ctx, action);
                    }
                }
                Page::Keychain => match keychain::list_ui(ui, &self.store.vault) {
                    Some(KeychainClick::New(kind)) => {
                        self.host_editor = None;
                        self.identity_editor = Some(IdentityEditor::new(kind));
                    }
                    Some(KeychainClick::Edit(id)) => {
                        if let Some(ident) = self.store.vault.identity(id) {
                            self.host_editor = None;
                            self.identity_editor = Some(IdentityEditor::edit(ident, &self.secrets));
                        }
                    }
                    None => {}
                },
                Page::KnownHosts => {
                    if let Some(msg) = vault::known_hosts_ui(ui) {
                        self.toast(msg, Status::Good);
                    }
                }
                Page::Settings => self.settings_ui(ui),
            });
    }

    fn hosts_action(&mut self, ctx: &egui::Context, action: HostsAction) {
        match action {
            HostsAction::New => {
                self.identity_editor = None;
                self.host_editor = Some(HostEditor::new_host());
            }
            HostsAction::Edit(id) => {
                if let Some(h) = self.store.vault.host(id) {
                    self.identity_editor = None;
                    self.host_editor = Some(HostEditor::edit(h, &self.store.vault, &self.secrets));
                }
            }
            HostsAction::Connect(id) => self.connect_host(ctx, id),
            HostsAction::Duplicate(id) => {
                if let Some(h) = self.store.vault.host(id) {
                    let copy = Host { id: Uuid::new_v4(), label: format!("{} (copy)", h.display_name()), ..h.clone() };
                    let mut editor = HostEditor::edit(&copy, &self.store.vault, &self.secrets);
                    editor.is_new = true;
                    self.host_editor = Some(editor);
                }
            }
            HostsAction::Delete(id) => self.confirm = Some(Confirm::DeleteHost(id)),
            HostsAction::QuickConnect(text) => self.quick_connect(ctx, &text),
        }
    }

    fn host_editor_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(editor) = self.host_editor.as_mut() else { return };
        let action = editor.ui(ui, &self.store.vault, &self.secrets);
        match action {
            EditorAction::None => {}
            EditorAction::Close => self.host_editor = None,
            EditorAction::Delete => self.confirm = Some(Confirm::DeleteHost(editor.draft.id)),
            EditorAction::NewIdentity(kind) => {
                let mut ie = IdentityEditor::new(kind);
                ie.attach_to_editor = true;
                self.identity_editor = Some(ie);
            }
            EditorAction::Save | EditorAction::SaveAndConnect => {
                if !editor.commit(&mut self.store.vault) {
                    return;
                }
                let pw_result = editor.save_password(&self.secrets);
                let host = editor.draft.clone();
                editor.is_new = false;
                self.store.vault.upsert_host(host.clone());
                self.save_vault();
                match pw_result {
                    Err(e) => self.toast(format!("Saved, but the password could not be stored: {e}"), Status::Warning),
                    Ok(()) => self.toast(format!("Saved {}", host.display_name()), Status::Good),
                }
                if matches!(action, EditorAction::SaveAndConnect) {
                    self.host_editor = None;
                    self.connect_host(ctx, host.id);
                }
            }
        }
    }

    fn identity_editor_ui(&mut self, ui: &mut Ui) {
        let Some(editor) = self.identity_editor.as_mut() else { return };
        match editor.ui(ui, &self.secrets) {
            IdentityAction::None => {}
            IdentityAction::Close => self.identity_editor = None,
            IdentityAction::Delete => self.confirm = Some(Confirm::DeleteIdentity(editor.draft.id)),
            IdentityAction::Save => {
                if !editor.commit() {
                    return;
                }
                let secret_result = editor.save_secrets(&self.secrets);
                let ident = editor.draft.clone();
                let attach = editor.attach_to_editor;
                self.store.vault.upsert_identity(ident.clone());
                self.save_vault();
                match secret_result {
                    Ok(()) => self.toast(format!("Saved {}", ident.label), Status::Good),
                    Err(e) => self.toast(format!("Saved, but the key could not be stored in the keychain: {e}"), Status::Critical),
                }
                if attach && let Some(he) = self.host_editor.as_mut() {
                    he.attach_identity(ident.id);
                }
                self.identity_editor = None;
            }
        }
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        page_header(ui, "Settings", "Terminal behaviour, updates and where sshrr keeps your data.");
        let before = self.settings.clone();
        let width = ui.available_width().min(640.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.settings_cards(ui, width));
        if before != self.settings {
            if let Err(e) = self.settings.save() {
                self.toast(format!("Could not save settings: {e}"), Status::Critical);
            }
            if let Some(u) = &self.updater {
                u.configure(self.settings.check_updates, self.settings.prerelease_updates);
            }
        }
    }

    fn update_action(&mut self, ctx: &egui::Context, action: UpdateAction) {
        let Some(updater) = &self.updater else { return };
        match action {
            UpdateAction::Check => updater.check_now(),
            UpdateAction::Download => updater.download(),
            UpdateAction::Restart => {
                if self.tabs.iter().any(|t| t.state == State::Connected) {
                    self.confirm = Some(Confirm::Restart);
                } else {
                    self.restart_to_update(ctx);
                }
            }
        }
    }

    /// Start the installer (it waits for sshrr to exit) and close the window.
    fn restart_to_update(&mut self, ctx: &egui::Context) {
        let Some(updater) = &self.updater else { return };
        match updater.install_on_exit(true) {
            Ok(true) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Ok(false) => self.toast("There is no downloaded update to install.", Status::Warning),
            Err(e) => self.toast(format!("The update couldn't start: {e}"), Status::Critical),
        }
    }

    fn settings_cards(&mut self, ui: &mut Ui, width: f32) {
        theme::card().show(ui, |ui| {
            ui.set_width(width - 36.0);
            widgets::card_heading(ui, "Terminal");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Font size").color(TOKENS.text_secondary));
                ui.add(egui::Slider::new(&mut self.settings.font_size, Settings::MIN_FONT..=Settings::MAX_FONT).step_by(1.0).suffix(" pt"));
            });
            ui.checkbox(&mut self.settings.copy_on_select, "Copy selected text automatically");
            ui.checkbox(&mut self.settings.confirm_close, "Ask before closing a connected tab");
        });
        ui.add_space(12.0);
        theme::card().show(ui, |ui| {
            ui.set_width(width - 36.0);
            widgets::card_heading(ui, "Keyboard");
            egui::Grid::new("shortcuts").num_columns(2).spacing(vec2(16.0, 10.0)).show(ui, |ui| {
                for (keys, what) in [
                    ("Ctrl+C", "Copy the selection; with nothing selected, interrupt the program"),
                    ("Ctrl+V  ·  Ctrl+Shift+V", "Paste"),
                    ("Shift+PageUp / PageDown", "Scroll back through output"),
                    ("Shift+drag", "Select text inside programs that use the mouse"),
                    ("Ctrl+Tab", "Next tab (Ctrl+Shift+Tab: previous)"),
                    ("Ctrl+Shift+K", "Find a host or quick-connect"),
                    ("Ctrl+Shift+N", "New host"),
                    ("Ctrl+=  ·  Ctrl+-", "Terminal font size"),
                ] {
                    widgets::keycap(ui, keys);
                    ui.label(RichText::new(what).color(TOKENS.text_secondary));
                    ui.end_row();
                }
            });
        });
        ui.add_space(12.0);
        theme::card().show(ui, |ui| {
            ui.set_width(width - 36.0);
            widgets::card_heading(ui, "Storage");
            for (what, path) in
                [("Vault", self.store.path().display().to_string()), ("Known hosts", sshrr_core::paths::known_hosts_file().display().to_string())]
            {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(what).color(TOKENS.text_secondary));
                    ui.label(RichText::new(path).font(egui::FontId::monospace(12.0)).color(TOKENS.text_muted));
                });
            }
            match self.secrets.fallback_reason() {
                None => widgets::status(ui, Status::Good, "Passwords, passphrases and imported keys are kept in the system keychain."),
                Some(r) => widgets::status(ui, Status::Warning, &format!("System keychain unavailable: {r}. Secrets last until sshrr closes.")),
            }
        });
        ui.add_space(12.0);
        let action = theme::card()
            .show(ui, |ui| {
                ui.set_width(width - 36.0);
                updates::card(ui, self.updater.as_ref(), &mut self.settings)
            })
            .inner;
        if let Some(action) = action {
            self.update_action(&ui.ctx().clone(), action);
        }
        ui.add_space(12.0);
        theme::card().show(ui, |ui| {
            ui.set_width(width - 36.0);
            widgets::card_heading(ui, "About");
            let line = sshrr_core::build_info::version_line("sshrr");
            ui.label(RichText::new(&line).font(egui::FontId::monospace(12.5)).color(TOKENS.text_secondary));
            widgets::hint(ui, "Include this line when you report a problem.");
        });
    }

    fn session_view(&mut self, ui: &mut Ui, tab_id: u64) {
        let ctx = ui.ctx().clone();
        let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) else {
            self.active = Active::Vault;
            return;
        };
        let mut reconnect = false;
        let mut close = false;
        let mut edit_host = None;
        let mut font_delta = 0.0;
        egui::Panel::bottom("status").exact_size(28.0).frame(egui::Frame::new().fill(TOKENS.bg_sidebar).inner_margin(Margin::symmetric(12, 0))).show(
            ui,
            |ui| {
                font_delta = status_bar(ui, &self.tabs[index], self.settings.font_size);
            },
        );
        egui::CentralPanel::default().frame(egui::Frame::new().fill(TOKENS.bg_terminal)).show(ui, |ui| {
            let tab = &mut self.tabs[index];
            let out = terminal_view::show(ui, tab, &self.settings);
            if let Some(text) = out.copied {
                ctx.copy_text(text);
            }
            font_delta += out.font_delta;
            let area = ui.max_rect();
            match tab.state.clone() {
                State::Connecting(status) => overlay(ui, area, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(18.0).color(TOKENS.accent_text));
                        ui.label(RichText::new(format!("Connecting to {}", tab.name)).font(theme::heading_font()).color(TOKENS.text));
                    });
                    ui.label(RichText::new(tab.target()).font(egui::FontId::monospace(12.5)).color(TOKENS.text_muted));
                    ui.add_space(2.0);
                    ui.label(RichText::new(status).color(TOKENS.text_secondary));
                    ui.add_space(6.0);
                    if widgets::secondary_button(ui, "Cancel").clicked() {
                        close = true;
                    }
                }),
                State::Closed { error, exit_status, cancelled } => overlay(ui, area, |ui| {
                    match &error {
                        None if cancelled => {
                            ui.horizontal(|ui| {
                                icons::icon(ui, Icon::Info, 16.0, TOKENS.text_secondary);
                                ui.label(RichText::new("Login cancelled").font(theme::heading_font()).color(TOKENS.text));
                            });
                            ui.label(RichText::new("You cancelled the login. Reconnect to try again.").color(TOKENS.text_secondary));
                        }
                        Some(e) => {
                            widgets::status(ui, Status::Critical, "Connection failed");
                            ui.add(egui::Label::new(RichText::new(e).color(TOKENS.text_secondary)).wrap());
                        }
                        None => {
                            ui.horizontal(|ui| {
                                icons::icon(ui, Icon::Terminal, 16.0, TOKENS.text_secondary);
                                ui.label(RichText::new("Session ended").font(theme::heading_font()).color(TOKENS.text));
                            });
                            if let Some(code) = exit_status {
                                ui.label(RichText::new(format!("The shell exited with status {code}.")).color(TOKENS.text_secondary));
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if widgets::primary_icon_button(ui, Icon::Refresh, "Reconnect").clicked() {
                            reconnect = true;
                        }
                        if tab.host_id.is_some() && widgets::secondary_icon_button(ui, Icon::Edit, "Edit host").clicked() {
                            edit_host = tab.host_id;
                        }
                        if widgets::secondary_button(ui, "Close tab").clicked() {
                            close = true;
                        }
                        widgets::keycap(ui, "Enter");
                        widgets::hint(ui, "reconnects");
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        reconnect = true;
                    }
                }),
                State::Connected => {}
            }
        });
        if font_delta != 0.0 {
            self.settings.font_size = (self.settings.font_size + font_delta).clamp(Settings::MIN_FONT, Settings::MAX_FONT);
            let _ = self.settings.save();
        }
        if reconnect {
            self.reconnect(&ctx, tab_id);
        }
        if close {
            self.close_tab(tab_id);
        }
        if let Some(hid) = edit_host
            && let Some(h) = self.store.vault.host(hid)
        {
            self.host_editor = Some(HostEditor::edit(h, &self.store.vault, &self.secrets));
            self.page = Page::Hosts;
            self.active = Active::Vault;
        }
    }

    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm else { return };
        let (title, body, button) = match confirm {
            Confirm::DeleteHost(id) => {
                let name = self.store.vault.host(*id).map(|h| h.display_name()).unwrap_or_default();
                (format!("Delete {name}?"), "The host and its saved password are removed. Open sessions stay open.".to_owned(), "Delete host")
            }
            Confirm::DeleteIdentity(id) => {
                let name = self.store.vault.identity(*id).map(|i| i.label.clone()).unwrap_or_default();
                let used = self.store.vault.hosts.iter().filter(|h| h.identity == Some(*id)).count();
                (
                    format!("Delete {name}?"),
                    format!(
                        "The key is removed from sshrr and the system keychain and detached from {used} host{}. Key files on disk are not touched.",
                        if used == 1 { "" } else { "s" }
                    ),
                    "Delete key",
                )
            }
            Confirm::CloseTab(id) => {
                let name = self.tabs.iter().find(|t| t.id == *id).map(|t| t.title()).unwrap_or_default();
                (format!("Close {name}?"), "The connection is still open; closing the tab disconnects it.".to_owned(), "Disconnect")
            }
            Confirm::Restart => {
                let open = self.tabs.iter().filter(|t| t.state == State::Connected).count();
                let plural = if open == 1 { "" } else { "s" };
                (
                    "Restart to update?".to_owned(),
                    format!("sshrr closes to install the update and starts again. {open} open connection{plural} will be closed."),
                    "Restart",
                )
            }
        };
        let mut yes = false;
        let mut no = false;
        let modal = dialogs::modal("confirm").show(ctx, |ui| {
            ui.set_width(400.0);
            dialogs::header(ui, Icon::Alert, TOKENS.critical, &title);
            ui.add(egui::Label::new(RichText::new(&body).color(TOKENS.text_secondary)).wrap());
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::danger_button(ui, button).clicked() {
                    yes = true;
                }
                if widgets::secondary_button(ui, "Cancel").clicked() {
                    no = true;
                }
            });
        });
        if modal.should_close() {
            no = true;
        }
        if yes {
            match self.confirm.take() {
                Some(Confirm::DeleteHost(id)) => {
                    self.store.vault.remove_host(id);
                    let _ = self.secrets.delete(SecretKey::HostPassword(id));
                    if self.host_editor.as_ref().is_some_and(|e| e.draft.id == id) {
                        self.host_editor = None;
                    }
                    self.save_vault();
                }
                Some(Confirm::DeleteIdentity(id)) => {
                    self.store.vault.remove_identity(id);
                    let _ = self.secrets.delete(SecretKey::IdentityPrivateKey(id));
                    let _ = self.secrets.delete(SecretKey::IdentityPassphrase(id));
                    self.identity_editor = None;
                    if let Some(he) = self.host_editor.as_mut()
                        && he.draft.identity == Some(id)
                    {
                        he.draft.identity = None;
                    }
                    self.save_vault();
                }
                Some(Confirm::CloseTab(id)) => self.close_tab(id),
                Some(Confirm::Restart) => self.restart_to_update(ctx),
                None => {}
            }
        } else if no {
            self.confirm = None;
        }
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.at.elapsed() < Duration::from_secs(6));
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let bottom = if matches!(self.active, Active::Tab(_)) { -44.0 } else { -16.0 };
        egui::Area::new(egui::Id::unique("toasts")).anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, bottom)).order(egui::Order::Tooltip).show(ctx, |ui| {
            for t in &self.toasts {
                let resp = egui::Frame::new()
                    .fill(TOKENS.bg_raised)
                    .stroke(Stroke::new(1.0, TOKENS.border_subtle))
                    .corner_radius(CornerRadius::same(TOKENS.radius_md))
                    .inner_margin(Margin { left: 16, right: 14, top: 10, bottom: 10 })
                    .shadow(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) })
                    .show(ui, |ui| {
                        ui.set_max_width(400.0);
                        ui.horizontal_top(|ui| {
                            icons::icon(ui, t.kind.icon(), 16.0, t.kind.color());
                            ui.add(egui::Label::new(RichText::new(&t.text).color(TOKENS.text)).wrap());
                        });
                    })
                    .response;
                // A coloured edge marks the kind; the icon says it in shape too.
                let edge = Rect::from_min_size(resp.rect.min + vec2(0.0, 8.0), vec2(3.0, resp.rect.height() - 16.0));
                ui.painter().rect_filled(edge, CornerRadius::same(2), t.kind.color());
                ui.add_space(8.0);
            }
        });
    }
}

impl eframe::App for SshrrApp {
    /// Only the window geometry is persisted (see `apps/sshrr`); egui's own memory would also
    /// keep text-field state, which has no business on disk next to the vault.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_sessions(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(ui);
        self.top_bar(ui);
        match self.active {
            Active::Vault => self.vault_view(ui),
            Active::Tab(id) => self.session_view(ui, id),
        }
        // Questions from any tab are shown wherever the user is.
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.host_key.is_some()) {
            dialogs::host_key(&ctx, tab);
        } else if let Some(tab) = self.tabs.iter_mut().find(|t| t.prompt.is_some()) {
            dialogs::prompt(&ctx, tab);
        }
        self.confirm_ui(&ctx);
        self.toasts_ui(&ctx);

        // Connections that are still logging in keep the spinner moving.
        if self.tabs.iter().any(|t| matches!(t.state, State::Connecting(_))) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        // The download's progress bar moves.
        if self.updater.as_ref().is_some_and(|u| matches!(u.status(), sshrr_update::Status::Downloading(_))) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self) {
        for tab in &self.tabs {
            tab.close();
        }
        // A downloaded update installs once sshrr has exited (already started by "Restart").
        if let Some(u) = &self.updater
            && let Err(e) = u.install_on_exit(false)
        {
            log::warn!("updates: {e}");
        }
    }
}

/// Short words and colour for a session state. The words go into accessible names and the
/// status bar, so colour is never the only signal.
fn state_words(state: &State) -> (Color32, &'static str) {
    match state {
        State::Connected => (TOKENS.good, "connected"),
        State::Connecting(_) => (TOKENS.warning, "connecting"),
        State::Closed { error: Some(_), .. } => (TOKENS.critical, "failed"),
        State::Closed { cancelled: true, .. } => (TOKENS.text_muted, "cancelled"),
        State::Closed { .. } => (TOKENS.text_muted, "disconnected"),
    }
}

struct TabLook {
    icon: Icon,
    title: String,
    selected: bool,
    /// Status colour and words for session tabs; `None` for the Vault tab.
    state: Option<(Color32, &'static str)>,
    attention: bool,
}

impl TabLook {
    fn vault(selected: bool) -> Self {
        Self { icon: Icon::Server, title: "Vault".into(), selected, state: None, attention: false }
    }

    fn session(tab: &SessionTab, selected: bool) -> Self {
        Self {
            icon: Icon::Terminal,
            title: tab.title(),
            selected,
            state: Some(state_words(&tab.state)),
            attention: tab.host_key.is_some() || tab.prompt.is_some(),
        }
    }
}

/// A tab in the top bar. Returns the tab's response and whether its close button was hit.
fn tab_button(ui: &mut Ui, look: TabLook) -> (egui::Response, bool) {
    let font = theme::body_font();
    let text_w = ui.fonts_mut(|f| f.layout_no_wrap(look.title.clone(), font.clone(), TOKENS.text).size().x).min(200.0);
    let closable = look.state.is_some();
    let width = 12.0 + 16.0 + 8.0 + text_w + if closable { 32.0 } else { 14.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    if look.selected {
        p.rect_filled(rect, CornerRadius::same(TOKENS.radius_sm + 2), TOKENS.bg_card);
        p.rect_stroke(rect, CornerRadius::same(TOKENS.radius_sm + 2), Stroke::new(1.0, TOKENS.border_subtle), StrokeKind::Inside);
    } else if hovered {
        p.rect_filled(rect, CornerRadius::same(TOKENS.radius_sm + 2), TOKENS.bg_raised);
    }
    if resp.has_focus() {
        p.rect_stroke(rect, CornerRadius::same(TOKENS.radius_sm + 2), Stroke::new(1.5, TOKENS.focus), StrokeKind::Inside);
    }
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0));
    let fg = if look.selected { TOKENS.text } else { TOKENS.text_secondary };
    icons::paint(p, icon_rect, look.icon, fg);
    if let Some((c, _)) = look.state {
        let dot = icon_rect.right_bottom() + vec2(0.0, 0.0);
        p.circle_filled(dot, 4.5, TOKENS.bg_sidebar);
        p.circle_filled(dot, 3.2, c);
    }
    if look.attention {
        p.circle_filled(pos2(icon_rect.right(), icon_rect.top()), 3.5, TOKENS.warning);
    }
    let mut job = egui::text::LayoutJob::simple_singleline(look.title.clone(), font, fg);
    job.wrap = egui::text::TextWrapping::truncate_at_width(text_w + 1.0);
    let galley = p.layout_job(job);
    p.galley(pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    let name = match look.state {
        Some((_, words)) => format!("{}, {words}{}", look.title, if look.attention { ", needs your answer" } else { "" }),
        None => look.title.clone(),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, look.selected, &name));
    let mut closed = false;
    if closable {
        let close_rect = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
        let close_resp = ui.interact(close_rect, resp.id.with("close"), Sense::click());
        if close_resp.hovered() {
            ui.painter().rect_filled(close_rect, CornerRadius::same(4), TOKENS.bg_selected);
        }
        if hovered || look.selected || close_resp.hovered() {
            icons::paint(ui.painter(), close_rect.shrink(4.0), Icon::Close, TOKENS.text_secondary);
        }
        let close_name = format!("Close {}", look.title);
        close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &close_name));
        closed = close_resp.clicked();
    }
    (resp, closed)
}

fn nav_button(ui: &mut Ui, icon: Icon, label: &str, count: Option<usize>, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let p = ui.painter();
    let radius = CornerRadius::same(TOKENS.radius_sm + 2);
    if selected {
        p.rect_filled(rect, radius, TOKENS.bg_selected);
        p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 9.0), vec2(3.0, 18.0)), CornerRadius::same(2), TOKENS.accent_text);
    } else if resp.hovered() {
        p.rect_filled(rect, radius, TOKENS.bg_raised);
    }
    if resp.has_focus() {
        p.rect_stroke(rect, radius, Stroke::new(1.5, TOKENS.focus), StrokeKind::Inside);
    }
    let color = if selected { TOKENS.text } else { TOKENS.text_secondary };
    icons::paint(
        p,
        Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(17.0, 17.0)),
        icon,
        if selected { TOKENS.accent_text } else { color },
    );
    let right = if let Some(n) = count {
        let g = p.layout_no_wrap(n.to_string(), theme::small_font(), TOKENS.text_muted);
        let w = g.size().x;
        p.galley(pos2(rect.right() - 10.0 - w, rect.center().y - g.size().y / 2.0), g, TOKENS.text_muted);
        w + 16.0
    } else {
        8.0
    };
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), theme::body_font(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 40.0 - right);
    let galley = p.layout_job(job);
    p.galley(pos2(rect.left() + 38.0, rect.center().y - galley.size().y / 2.0), galley, color);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
    resp
}

/// Page title with a one-line description.
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(theme::display_font()).color(TOKENS.text));
    ui.label(RichText::new(subtitle).color(TOKENS.text_muted));
    ui.add_space(14.0);
}

/// The strip under a terminal: state, target, login method, size and font controls.
/// Returns a font-size change.
fn status_bar(ui: &mut Ui, tab: &SessionTab, font_size: f32) -> f32 {
    let mut delta = 0.0;
    let (color, words) = state_words(&tab.state);
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
        ui.label(RichText::new(words).font(theme::small_font()).color(TOKENS.text_secondary));
        ui.label(RichText::new("·").color(TOKENS.text_muted));
        ui.label(RichText::new(tab.target()).font(egui::FontId::monospace(12.0)).color(TOKENS.text_secondary));
        if let Some(m) = &tab.auth_method {
            ui.label(RichText::new("·").color(TOKENS.text_muted));
            icons::icon(ui, if m.contains("password") { Icon::Lock } else { Icon::Key }, 13.0, TOKENS.text_muted);
            ui.label(RichText::new(m).font(theme::small_font()).color(TOKENS.text_muted));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icons::icon_button(ui, Icon::Plus, 12.0, "Larger text (Ctrl+=)").clicked() {
                delta = 1.0;
            }
            ui.label(RichText::new(format!("{font_size:.0} pt")).font(theme::small_font()).color(TOKENS.text_muted));
            if icons::icon_button(ui, Icon::Minus, 12.0, "Smaller text (Ctrl+-)").clicked() {
                delta = -1.0;
            }
            if let Ok(t) = tab.terminal.lock() {
                ui.label(RichText::new(format!("{}×{}", t.cols(), t.rows())).font(theme::small_font()).color(TOKENS.text_muted));
            }
        });
    });
    delta
}

/// A card centred over the terminal (connecting, disconnected).
fn overlay(ui: &mut Ui, area: Rect, content: impl FnOnce(&mut Ui)) {
    // Dim the terminal behind the card.
    ui.painter().rect_filled(area, CornerRadius::ZERO, Color32::from_black_alpha(90));
    let width = 460.0_f32.min(area.width() - 40.0);
    egui::Area::new(ui.scope_id().with("overlay")).pivot(Align2::CENTER_CENTER).fixed_pos(area.center()).order(egui::Order::Foreground).show(
        ui.ctx(),
        |ui| {
            egui::Frame::new()
                .fill(TOKENS.bg_card)
                .stroke(Stroke::new(1.0, TOKENS.border_subtle))
                .corner_radius(CornerRadius::same(TOKENS.radius_lg))
                .inner_margin(Margin::same(20))
                .shadow(egui::Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(140) })
                .show(ui, |ui| {
                    ui.set_width(width - 40.0);
                    content(ui);
                });
        },
    );
}
