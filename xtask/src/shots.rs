//! `cargo xtask screenshots`: the README's screenshots and the repository's social preview,
//! rendered from the real app (egui_kittest, as the UI tests drive it) into `docs/images/`.
//!
//! The vault is made up for the pictures: documentation-only addresses (RFC 5737, `example.com`)
//! in a temporary config folder, and secrets kept in memory. The terminal shot needs the
//! throwaway test server (`testing/sshd/run.sh`, `SSHRR_TEST_SSHD=127.0.0.1:2222`); without it,
//! that one is left as it was.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sshrr_core::{Group, Host, Store};
use sshrr_ui::{AppOptions, SshrrApp};
use uuid::Uuid;

type App = Harness<'static, SshrrApp>;

pub fn screenshots(root: &Path) -> Result<()> {
    let out = root.join("docs/images");
    std::fs::create_dir_all(&out)?;
    let config = std::env::temp_dir().join(format!("sshrr-screenshots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&config);
    std::fs::create_dir_all(&config)?;
    sshrr_core::paths::set_config_dir(&config);
    demo_vault()?;

    let mut h = app();
    h.run_steps(4);
    save(&mut h, &out.join("vault.png"))?;

    h.get_all_by_label_contains("web-1,").next().context("web-1's card")?.click();
    h.run_steps(4);
    save(&mut h, &out.join("host-editor.png"))?;
    drop(h);

    match std::env::var("SSHRR_TEST_SSHD").ok().and_then(|t| t.rsplit_once(':').map(|(a, p)| (a.to_owned(), p.to_owned()))) {
        Some((addr, port)) => terminal(&addr, &port, &out.join("terminal.png"))?,
        None => eprintln!("terminal.png left as it was: start testing/sshd/run.sh and set SSHRR_TEST_SSHD=127.0.0.1:2222"),
    }

    social_card(&out.join("vault.png"), &out.join("social-preview.png"))?;
    let _ = std::fs::remove_dir_all(&config);
    Ok(())
}

fn app() -> App {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(|cc| SshrrApp::with_options(cc, AppOptions { memory_secrets: true, update_feed: None }))
}

fn save(h: &mut App, path: &Path) -> Result<()> {
    // No mouse pointer in the picture.
    h.event(egui::Event::PointerGone);
    h.run_steps(2);
    let img = h.render().map_err(|e| anyhow!("rendering {}: {e}", path.display()))?;
    img.save(path).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// A vault of made-up hosts: groups, nesting and tags, as a team's might look.
fn demo_vault() -> Result<()> {
    let mut store = Store::open(sshrr_core::paths::vault_file())?;
    let v = &mut store.vault;
    let mut group = |name: &str, parent: Option<Uuid>| {
        let id = Uuid::new_v4();
        v.groups.push(Group { id, name: name.to_owned(), parent });
        id
    };
    let prod = group("Production", None);
    let web = group("Web", Some(prod));
    let db = group("Databases", Some(prod));
    let staging = group("Staging", None);
    let lab = group("Home lab", None);
    let hosts = [
        ("web-1", "deploy", "web-1.example.com", 22, Some(web), &["prod", "eu"][..]),
        ("web-2", "deploy", "web-2.example.com", 22, Some(web), &["prod", "us"][..]),
        ("db-primary", "postgres", "203.0.113.10", 2222, Some(db), &["prod"][..]),
        ("db-replica", "postgres", "203.0.113.11", 2222, Some(db), &["prod"][..]),
        ("staging", "ci", "staging.example.net", 22, Some(staging), &["ci"][..]),
        ("bastion", "ops", "198.51.100.7", 22, None, &["jump"][..]),
        ("raspberry-pi", "pi", "192.0.2.20", 22, Some(lab), &["home"][..]),
        ("nas", "admin", "192.0.2.30", 22, Some(lab), &["home", "backup"][..]),
    ];
    for (label, user, address, port, group, tags) in hosts {
        store.vault.upsert_host(Host {
            label: label.into(),
            username: user.into(),
            address: address.into(),
            port,
            group,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            ..Host::default()
        });
    }
    store.save()?;
    Ok(())
}

/// Step until `done` or `secs` pass.
fn wait(h: &mut App, secs: u64, done: impl Fn(&App) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        h.step();
        if done(h) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

fn fill(h: &mut App, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.step();
}

fn screen(h: &App) -> String {
    h.state().test_tabs().first().map(|t| t.2.clone()).unwrap_or_default()
}

fn type_line(h: &mut App, line: &str) {
    h.get_by_label_contains("Terminal:").type_text(line);
    h.step();
    h.key_press(Key::Enter);
    h.step();
}

/// A session on the test server running htop.
fn terminal(addr: &str, port: &str, path: &Path) -> Result<()> {
    let mut h = app();
    h.run_steps(3);
    h.get_all_by_label("New host").next().context("New host button")?.click();
    h.run_steps(3);
    fill(&mut h, "IP or Hostname", addr);
    fill(&mut h, "Label", "lab-server");
    fill(&mut h, "SSH port", port);
    fill(&mut h, "Username", "tester");
    // The test server's throwaway user (testing/sshd), kept in memory only.
    fill(&mut h, "Password", "tester");
    h.get_by_label("Connect").click();
    if !wait(&mut h, 20, |h| h.query_by_label("Trust and save").is_some()) {
        bail!("no host key question from the test server");
    }
    h.get_by_label("Trust and save").click();
    if !wait(&mut h, 20, |h| screen(h).contains('$')) {
        bail!("no shell prompt from the test server");
    }
    type_line(&mut h, "htop");
    if !wait(&mut h, 10, |h| screen(h).contains("F10")) {
        bail!("htop didn't start");
    }
    // Time for htop to fill in its meters, and for the "Saved" notice (six seconds) to go.
    let end = Instant::now() + Duration::from_secs(7);
    while Instant::now() < end {
        h.step();
        std::thread::sleep(Duration::from_millis(30));
    }
    save(&mut h, path)?;
    h.key_press(Key::F10);
    h.run_steps(3);
    Ok(())
}

/// The repository's social preview (1280 × 640, GitHub's recommended size): the app mark, the
/// name, what it is, and the vault screenshot.
fn social_card(shot: &Path, path: &Path) -> Result<()> {
    let shot = read_png(shot)?;
    let icon_size = 256;
    let icon = egui::ColorImage::from_rgba_unmultiplied([icon_size, icon_size], &sshrr_ui::app_icon_rgba(icon_size as u32));
    let mut textures: Option<(egui::TextureHandle, egui::TextureHandle)> = None;
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 640.0)).build_ui(move |ui| {
        let ctx = ui.ctx().clone();
        let (icon_tex, shot_tex) = textures.get_or_insert_with(|| {
            sshrr_ui::apply_style(&ctx);
            (
                ctx.load_texture("icon", icon.clone(), egui::TextureOptions::LINEAR),
                ctx.load_texture("shot", shot.clone(), egui::TextureOptions::LINEAR),
            )
        });
        let p = ui.painter();
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 640.0));
        let bg = egui::Color32::from_rgb(0x13, 0x16, 0x1e);
        let accent = egui::Color32::from_rgb(0x66, 0x56, 0xe8);
        p.rect_filled(full, 0.0, bg);
        // The screenshot, leaning off the right edge.
        let shot_rect = egui::Rect::from_min_size(egui::pos2(600.0, 110.0), egui::vec2(820.0, 512.5));
        p.rect_filled(shot_rect.expand(10.0).translate(egui::vec2(0.0, 14.0)), 18.0, egui::Color32::from_black_alpha(120));
        p.rect_filled(shot_rect.expand(1.0), 13.0, egui::Color32::from_rgb(0x34, 0x39, 0x4a));
        egui::Image::new((shot_tex.id(), shot_rect.size())).corner_radius(12.0).paint_at(ui, shot_rect);
        let p = ui.painter();
        // A soft accent glow behind the mark.
        p.circle_filled(egui::pos2(132.0, 152.0), 96.0, accent.gamma_multiply(0.10));
        egui::Image::new((icon_tex.id(), egui::vec2(112.0, 112.0)))
            .paint_at(ui, egui::Rect::from_min_size(egui::pos2(76.0, 96.0), egui::vec2(112.0, 112.0)));
        let p = ui.painter();
        let text = |pos: egui::Pos2, s: &str, size: f32, color: egui::Color32| {
            p.text(pos, egui::Align2::LEFT_TOP, s, egui::FontId::proportional(size), color);
        };
        text(egui::pos2(72.0, 262.0), "sshrr", 92.0, egui::Color32::WHITE);
        text(egui::pos2(76.0, 372.0), "A fast, native SSH client", 32.0, egui::Color32::from_rgb(0xe6, 0xe8, 0xef));
        text(egui::pos2(76.0, 430.0), "Host vault · keychain secrets", 22.0, egui::Color32::from_rgb(0xa9, 0xae, 0xbe));
        text(egui::pos2(76.0, 462.0), "Verified host keys · a full terminal", 22.0, egui::Color32::from_rgb(0xa9, 0xae, 0xbe));
        text(egui::pos2(76.0, 530.0), "Windows · macOS · Linux · FreeBSD", 22.0, egui::Color32::from_rgb(0xa3, 0x98, 0xff));
    });
    h.run_steps(3);
    let img = h.render().map_err(|e| anyhow!("rendering the social card: {e}"))?;
    img.save(path).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

fn read_png(path: &Path) -> Result<egui::ColorImage> {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?));
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().context("PNG too large")?];
    let info = reader.next_frame(&mut buf)?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        bail!("{} isn't 8-bit RGBA", path.display());
    }
    Ok(egui::ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &buf[..info.buffer_size()]))
}
