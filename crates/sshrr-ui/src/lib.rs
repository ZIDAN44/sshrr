//! sshrr-ui: the egui desktop interface — vault, host editor, keychain and terminal tabs.

mod app;
mod app_icon;
mod dialogs;
mod editor;
mod fonts;
mod icons;
mod keychain;
mod session;
mod settings;
mod terminal_view;
mod theme;
mod updates;
mod vault;
mod widgets;

pub use app::{AppOptions, SshrrApp};
pub use app_icon::app_icon_rgba;

/// sshrr's fonts and theme on `ctx`, for drawing outside the app (`cargo xtask screenshots`).
#[doc(hidden)]
pub fn apply_style(ctx: &egui::Context) {
    fonts::install(ctx);
    theme::apply(ctx);
}

/// The window icon: the app mark (see [`app_icon_rgba`]).
pub fn window_icon() -> egui::IconData {
    let size = 256;
    egui::IconData { rgba: app_icon_rgba(size), width: size, height: size }
}
