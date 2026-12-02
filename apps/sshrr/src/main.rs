//! sshrr desktop app.

// No console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("sshrr")
            .with_app_id("sshrr")
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([720.0, 460.0])
            .with_icon(sshrr_ui::window_icon()),
        // Window size and position are kept next to the vault, so `SSHRR_CONFIG_DIR` covers them too.
        persist_window: true,
        persistence_path: Some(sshrr_core::paths::config_dir().join("window.ron")),
        ..Default::default()
    };
    eframe::run_native("sshrr", options, Box::new(|cc| Ok(Box::new(sshrr_ui::SshrrApp::new(cc)))))
}
