//! The Updates card on the Settings page and the update notice in the sidebar (the updater itself
//! is `sshrr-update`).

use egui::{RichText, Ui};
use sshrr_update::{Status as Update, Updater};

use crate::icons::Icon;
use crate::settings::Settings;
use crate::theme::TOKENS;
use crate::widgets::{self, Status};

/// What the user asked of the updater.
pub enum UpdateAction {
    Check,
    Download,
    /// Install now and start sshrr again.
    Restart,
}

/// The Updates card's contents.
pub fn card(ui: &mut Ui, updater: Option<&Updater>, settings: &mut Settings) -> Option<UpdateAction> {
    widgets::card_heading(ui, "Updates");
    let Some(updater) = updater else {
        widgets::status(ui, Status::Info, "Update checks are off for this run.");
        return None;
    };
    let mut action = None;
    let version = updater.version();
    let kind = updater.kind();
    match &kind {
        Ok(k) => widgets::hint(ui, &format!("This copy: sshrr {version}, installed from the {}.", k.describe())),
        Err(why) => widgets::hint(ui, &format!("This copy: sshrr {version}. {why}")),
    }
    ui.add_space(4.0);
    let status = updater.status();
    let busy = matches!(status, Update::Checking | Update::Downloading(_));
    match &status {
        Update::Idle => widgets::status(ui, Status::Info, "Not checked yet."),
        Update::Checking => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(TOKENS.accent_text));
                ui.label(RichText::new("Checking for updates…").color(TOKENS.text_secondary));
            });
        }
        Update::UpToDate => widgets::status(ui, Status::Good, &format!("sshrr {version} is the newest release.")),
        Update::Available(offer) => {
            widgets::status(ui, Status::Info, &format!("sshrr {} is available.", offer.version));
            match (&offer.manual, &kind) {
                // The reason is already said above.
                (Some(why), Err(reason)) if why == reason => widgets::hint(ui, "Download it from the release page."),
                (Some(why), _) => widgets::hint(ui, &format!("{why} Download it from the release page.")),
                (None, Ok(k)) => widgets::hint(ui, &format!("Download it here: it's checked against the release's checksum. {}", k.how())),
                (None, Err(_)) => {}
            }
            ui.horizontal(|ui| {
                if offer.asset.is_some() && widgets::primary_icon_button(ui, Icon::Download, "Download update").clicked() {
                    action = Some(UpdateAction::Download);
                }
                release_notes(ui, &offer.page);
            });
        }
        Update::Downloading(offer) => {
            let (done, total) = updater.progress();
            let mb = |b: u64| b as f64 / 1_048_576.0;
            let text = if total > 0 {
                format!("Downloading sshrr {}: {:.1} of {:.1} MB", offer.version, mb(done), mb(total))
            } else {
                format!("Downloading sshrr {}: {:.1} MB", offer.version, mb(done))
            };
            let fraction = if total > 0 { done as f32 / total as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(fraction).text(text).desired_width(ui.available_width().min(420.0)));
        }
        Update::Ready(offer) => {
            widgets::status(ui, Status::Good, &format!("sshrr {} is downloaded and checked.", offer.version));
            if let Ok(k) = &kind {
                widgets::hint(ui, k.how());
            }
            ui.horizontal(|ui| {
                if kind.as_ref().is_ok_and(|k| k.can_restart()) && widgets::primary_icon_button(ui, Icon::Refresh, "Restart to update").clicked() {
                    action = Some(UpdateAction::Restart);
                }
                release_notes(ui, &offer.page);
            });
        }
        Update::Failed { error, offer } => {
            widgets::status(ui, Status::Warning, error);
            ui.horizontal(|ui| {
                if widgets::secondary_icon_button(ui, Icon::Refresh, "Try again").clicked() {
                    action = Some(if offer.as_ref().is_some_and(|o| o.asset.is_some()) { UpdateAction::Download } else { UpdateAction::Check });
                }
                if let Some(o) = offer {
                    release_notes(ui, &o.page);
                }
            });
        }
    }
    ui.add_space(6.0);
    ui.checkbox(&mut settings.check_updates, "Check for updates automatically");
    ui.checkbox(&mut settings.prerelease_updates, "Include pre-releases");
    if sshrr_update::auto_update_disabled() {
        widgets::hint(ui, &format!("Automatic checks are turned off on this computer ({}).", sshrr_update::NO_AUTO_UPDATE_ENV));
    }
    ui.add_space(4.0);
    let check = ui.add_enabled(!busy, egui::Button::new("Check now"));
    if check.clicked() {
        action = Some(UpdateAction::Check);
    }
    widgets::hint(ui, "sshrr asks GitHub for its newest release; nothing about you or your hosts is sent.");
    action
}

fn release_notes(ui: &mut Ui, page: &str) {
    if widgets::secondary_button(ui, "Release notes").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
    }
}

/// What the sidebar says about an update, if anything: its label.
pub fn sidebar_label(status: &Update) -> Option<String> {
    match status {
        Update::Available(o) => Some(format!("Update to {}", o.version)),
        Update::Downloading(o) => Some(format!("Downloading {}", o.version)),
        Update::Ready(o) => Some(format!("Restart to update to {}", o.version)),
        _ => None,
    }
}
