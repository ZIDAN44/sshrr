//! The terminal widget: paints a [`sshrr_term::Screen`] and turns keyboard and mouse input
//! into bytes for the server.

use std::time::Instant;

use egui::{
    CornerRadius, Event, EventFilter, FontId, ImeEvent, Key as EKey, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use sshrr_term::{
    CursorShape, Key, Modes, Mods, MouseAction, MouseButton, Screen, SelectKind, Terminal, encode_focus, encode_key, encode_mouse, encode_paste,
    encode_text,
};

use crate::session::{SessionTab, State};
use crate::settings::Settings;
use crate::theme::{TOKENS, rgb};

/// Per-tab widget state kept between frames.
#[derive(Debug, Default)]
pub struct ViewState {
    scroll_accum: f32,
    selecting: bool,
    mouse_held: Option<MouseButton>,
    last_mouse_cell: Option<(usize, usize)>,
    was_focused: bool,
}

const PAD: f32 = 6.0;
const IS_MAC: bool = cfg!(target_os = "macos");

/// Cell geometry for the current font.
#[derive(Debug, Clone, Copy)]
struct Grid {
    origin: Pos2,
    cw: f32,
    ch: f32,
    cols: usize,
    rows: usize,
}

impl Grid {
    /// The cell under `pos` (clamped into the grid) and whether the right half was hit.
    fn cell_at(&self, pos: Pos2) -> (usize, usize, bool) {
        let x = ((pos.x - self.origin.x) / self.cw).max(0.0);
        let y = ((pos.y - self.origin.y) / self.ch).max(0.0);
        let col = (x.floor() as usize).min(self.cols.saturating_sub(1));
        let row = (y.floor() as usize).min(self.rows.saturating_sub(1));
        (row, col, x.fract() > 0.5)
    }

    fn cell_rect(&self, row: usize, col: usize, width: usize) -> Rect {
        Rect::from_min_size(pos2(self.origin.x + col as f32 * self.cw, self.origin.y + row as f32 * self.ch), vec2(self.cw * width as f32, self.ch))
    }
}

fn mods(m: Modifiers) -> Mods {
    Mods { shift: m.shift, alt: m.alt, ctrl: m.ctrl }
}

/// Map an egui key to a terminal key. Plain character keys are left to `Event::Text`, except
/// with Ctrl held, where they become control characters.
fn map_key(key: EKey, m: Modifiers) -> Option<Key> {
    Some(match key {
        EKey::ArrowUp => Key::Up,
        EKey::ArrowDown => Key::Down,
        EKey::ArrowLeft => Key::Left,
        EKey::ArrowRight => Key::Right,
        EKey::Home => Key::Home,
        EKey::End => Key::End,
        EKey::PageUp => Key::PageUp,
        EKey::PageDown => Key::PageDown,
        EKey::Insert => Key::Insert,
        EKey::Delete => Key::Delete,
        EKey::Enter => Key::Enter,
        EKey::Tab => Key::Tab,
        EKey::Backspace => Key::Backspace,
        EKey::Escape => Key::Escape,
        EKey::F1 => Key::F(1),
        EKey::F2 => Key::F(2),
        EKey::F3 => Key::F(3),
        EKey::F4 => Key::F(4),
        EKey::F5 => Key::F(5),
        EKey::F6 => Key::F(6),
        EKey::F7 => Key::F(7),
        EKey::F8 => Key::F(8),
        EKey::F9 => Key::F(9),
        EKey::F10 => Key::F(10),
        EKey::F11 => Key::F(11),
        EKey::F12 => Key::F(12),
        EKey::Space if m.ctrl => Key::Char(' '),
        other if m.ctrl && !m.mac_cmd => {
            let name = other.symbol_or_name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Char(c),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// What the widget wants the app to do afterwards.
#[derive(Default)]
pub struct ViewOutput {
    pub copied: Option<String>,
    /// Font size change asked for with Ctrl+= / Ctrl+- / Ctrl+wheel.
    pub font_delta: f32,
}

pub fn show(ui: &mut Ui, tab: &mut SessionTab, settings: &Settings) -> ViewOutput {
    let mut output = ViewOutput::default();
    let font = FontId::monospace(settings.font_size);
    let (cw, ch) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let name = format!("Terminal: {}", tab.title());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
    if tab.wants_focus && tab.prompt.is_none() && tab.host_key.is_none() {
        resp.request_focus();
        tab.wants_focus = false;
    }
    if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
        resp.request_focus();
    }
    ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));

    let inner = rect.shrink(PAD);
    let grid = Grid {
        origin: inner.min,
        cw,
        ch,
        cols: ((inner.width() / cw).floor() as usize).max(2),
        rows: ((inner.height() / ch).floor() as usize).max(1),
    };

    let terminal = tab.terminal.clone();
    let Ok(mut term) = terminal.lock() else { return output };
    if term.resize(grid.cols, grid.rows, cw.round() as u16, ch.round() as u16)
        && let Some(s) = tab.session()
    {
        s.resize(grid.cols as u32, grid.rows as u32, (grid.cols as f32 * cw) as u32, (grid.rows as f32 * ch) as u32);
    }
    if let Some(deadline) = term.tick() {
        ui.ctx().request_repaint_after(deadline.saturating_duration_since(Instant::now()));
    }

    let modes = term.modes();
    let focused = resp.has_focus();
    let mut bytes = Vec::new();
    if focused != tab.view.was_focused {
        if let Some(b) = encode_focus(focused, modes) {
            bytes.extend(b);
        }
        tab.view.was_focused = focused;
    }
    let (events, modifiers) = ui.input(|i| (i.events.clone(), i.modifiers));
    let mut input = InputCtx {
        term: &mut term,
        view: &mut tab.view,
        bytes: &mut bytes,
        output: &mut output,
        grid,
        inner,
        modes,
        modifiers,
        erase: tab.erase,
        focused,
        hovered: resp.hovered(),
    };
    for event in &events {
        input.event(event);
    }
    input.selection(&resp, settings.copy_on_select);

    resp.context_menu(|ui| {
        if ui.add_enabled(term.has_selection(), egui::Button::new("Copy")).clicked() {
            output.copied = term.selection_text();
            ui.close();
        }
        if ui.button("Paste").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.close();
        }
        if ui.button("Select all").clicked() {
            term.select_all();
            ui.close();
        }
    });

    if !bytes.is_empty() {
        term.scroll_to_bottom();
    }
    let screen = term.screen();
    drop(term);
    if !bytes.is_empty() {
        tab.send(bytes);
    }

    if focused && let Some(c) = screen.cursor {
        let cursor_rect = grid.cell_rect(c.row, c.col, 1);
        ui.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Terminal, rect, cursor_rect, should_interrupt_composition: false });
        });
    }

    paint(ui, rect, &grid, &screen, &font, focused, tab.state == State::Connected);
    if let Some(at) = tab.bell_at {
        let age = at.elapsed().as_secs_f32();
        if age < 0.25 {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                CornerRadius::ZERO,
                Stroke::new(2.0, TOKENS.warning.gamma_multiply(1.0 - age * 3.0)),
                StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        } else {
            tab.bell_at = None;
        }
    }
    output
}

/// Everything input handling touches during one frame.
struct InputCtx<'a> {
    term: &'a mut Terminal,
    view: &'a mut ViewState,
    bytes: &'a mut Vec<u8>,
    output: &'a mut ViewOutput,
    grid: Grid,
    inner: Rect,
    modes: Modes,
    modifiers: Modifiers,
    erase: u8,
    focused: bool,
    hovered: bool,
}

impl InputCtx<'_> {
    fn event(&mut self, event: &Event) {
        match event {
            Event::Text(text) if self.focused => {
                // AltGr arrives as Ctrl+Alt on Windows: that is a character, not Meta.
                let meta = self.modifiers.alt && !self.modifiers.ctrl && !IS_MAC;
                self.bytes.extend(encode_text(text, meta));
            }
            Event::Ime(ImeEvent::Commit(text)) if self.focused => self.bytes.extend(text.as_bytes()),
            Event::Key { key, pressed: true, modifiers, .. } if self.focused => self.key(*key, *modifiers),
            Event::Copy if self.focused => self.copy(),
            Event::Cut if self.focused && !IS_MAC => self.bytes.push(0x18),
            Event::Paste(text) if self.focused => self.bytes.extend(encode_paste(text, self.modes)),
            Event::MouseWheel { unit, delta, modifiers, .. } if self.hovered => self.wheel(*unit, delta.y, *modifiers),
            Event::PointerButton { pos, button, pressed, modifiers } if self.modes.mouse_reporting() && !modifiers.shift => {
                self.pointer_button(*pos, *button, *pressed, *modifiers);
            }
            Event::PointerMoved(pos) if self.inner.contains(*pos) => self.pointer_moved(*pos),
            _ => {}
        }
    }

    fn key(&mut self, key: EKey, m: Modifiers) {
        if m.command && !m.shift && !m.alt {
            match key {
                EKey::Equals | EKey::Plus => return self.output.font_delta += 1.0,
                EKey::Minus => return self.output.font_delta -= 1.0,
                _ => {}
            }
        }
        // Shift+PageUp/PageDown/Home/End scroll the local scrollback, as in most terminals.
        if m.shift && !self.modes.alt_screen {
            match key {
                EKey::PageUp => return self.term.scroll_page(true),
                EKey::PageDown => return self.term.scroll_page(false),
                EKey::Home => return self.term.scroll(i32::MAX / 2),
                EKey::End => return self.term.scroll_to_bottom(),
                _ => {}
            }
        }
        if IS_MAC && m.mac_cmd {
            return;
        }
        if let Some(k) = map_key(key, m)
            && let Some(b) = encode_key(k, mods(m), self.modes, self.erase)
        {
            self.bytes.extend(b);
        }
    }

    /// Ctrl+C copies when something is selected (or with Shift); otherwise it interrupts.
    fn copy(&mut self) {
        if IS_MAC || self.modifiers.shift || self.term.has_selection() {
            self.output.copied = self.term.selection_text();
            if !IS_MAC {
                self.term.clear_selection();
            }
        } else {
            self.bytes.push(0x03);
        }
    }

    fn wheel(&mut self, unit: MouseWheelUnit, dy: f32, m: Modifiers) {
        if m.command {
            if dy != 0.0 {
                self.output.font_delta += dy.signum();
            }
            return;
        }
        let lines = match unit {
            MouseWheelUnit::Line => dy,
            MouseWheelUnit::Point => dy / self.grid.ch,
            MouseWheelUnit::Page => dy * self.grid.rows as f32,
        };
        self.view.scroll_accum += lines;
        let n = self.view.scroll_accum.trunc() as i32;
        self.view.scroll_accum -= n as f32;
        if n == 0 {
            return;
        }
        let (row, col) = self.view.last_mouse_cell.unwrap_or((0, 0));
        if self.modes.mouse_reporting() && !m.shift {
            let button = if n > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            for _ in 0..n.unsigned_abs().min(10) {
                self.bytes.extend(encode_mouse(Some(button), MouseAction::Press, col, row, mods(m), self.modes).unwrap_or_default());
            }
        } else if self.modes.alt_screen && self.modes.alternate_scroll {
            // Full-screen programs without mouse support (less, man) get arrow keys.
            let key = if n > 0 { Key::Up } else { Key::Down };
            for _ in 0..n.unsigned_abs().min(20) {
                self.bytes.extend(encode_key(key, Mods::default(), self.modes, self.erase).unwrap_or_default());
            }
        } else {
            self.term.scroll(n);
        }
    }

    fn pointer_button(&mut self, pos: Pos2, button: PointerButton, pressed: bool, m: Modifiers) {
        if !(self.inner.contains(pos) || (!pressed && self.view.mouse_held.is_some())) {
            return;
        }
        let b = match button {
            PointerButton::Primary => MouseButton::Left,
            PointerButton::Secondary => MouseButton::Right,
            PointerButton::Middle => MouseButton::Middle,
            _ => return,
        };
        let (row, col, _) = self.grid.cell_at(pos);
        let action = if pressed { MouseAction::Press } else { MouseAction::Release };
        self.view.mouse_held = pressed.then_some(b);
        self.bytes.extend(encode_mouse(Some(b), action, col, row, mods(m), self.modes).unwrap_or_default());
    }

    fn pointer_moved(&mut self, pos: Pos2) {
        let (row, col, _) = self.grid.cell_at(pos);
        if self.view.last_mouse_cell == Some((row, col)) {
            return;
        }
        self.view.last_mouse_cell = Some((row, col));
        if self.modes.mouse_reporting() {
            self.bytes.extend(encode_mouse(self.view.mouse_held, MouseAction::Move, col, row, mods(self.modifiers), self.modes).unwrap_or_default());
        }
    }

    /// Local selection with the mouse. When the program wants the mouse, Shift+drag still
    /// selects locally.
    fn selection(&mut self, resp: &egui::Response, copy_on_select: bool) {
        if self.modes.mouse_reporting() && !self.modifiers.shift {
            return;
        }
        let pos = resp.interact_pointer_pos();
        let grid = self.grid;
        let term = &mut *self.term;
        if let Some(p) = pos.filter(|_| resp.triple_clicked() || resp.double_clicked()) {
            let (r, c, h) = grid.cell_at(p);
            let kind = if resp.triple_clicked() { SelectKind::Line } else { SelectKind::Word };
            term.select_start(r, c, h, kind);
            term.select_update(r, c, h);
        } else if resp.clicked_by(PointerButton::Primary) {
            term.clear_selection();
        }
        if let Some(p) = pos.filter(|_| resp.drag_started_by(PointerButton::Primary)) {
            let (r, c, h) = grid.cell_at(p);
            let kind = if self.modifiers.alt { SelectKind::Block } else { SelectKind::Simple };
            term.select_start(r, c, h, kind);
            self.view.selecting = true;
        }
        if let Some(p) = pos.filter(|_| self.view.selecting && resp.dragged_by(PointerButton::Primary)) {
            // Dragging past the top or bottom edge scrolls.
            if p.y < self.inner.top() {
                term.scroll(1);
            } else if p.y > self.inner.bottom() {
                term.scroll(-1);
            }
            let (r, c, h) = grid.cell_at(p);
            term.select_update(r, c, h);
        }
        if self.view.selecting && resp.drag_stopped() {
            self.view.selecting = false;
            if copy_on_select {
                self.output.copied = term.selection_text();
            }
        }
    }
}

fn paint(ui: &Ui, rect: Rect, grid: &Grid, screen: &Screen, font: &FontId, focused: bool, live: bool) {
    let painter = ui.painter_at(rect);
    let default_bg = screen.background;
    painter.rect_filled(rect, CornerRadius::ZERO, rgb(default_bg));
    let cols = screen.cols.min(grid.cols);
    let rows = screen.rows.min(grid.rows);

    for row in 0..rows {
        let line = &screen.cells[row * screen.cols..row * screen.cols + cols];
        // Backgrounds, merged into runs.
        let mut col = 0;
        while col < cols {
            let bg = line[col].bg;
            let start = col;
            while col < cols && line[col].bg == bg {
                col += 1;
            }
            if bg != default_bg {
                painter.rect_filled(grid.cell_rect(row, start, col - start), CornerRadius::ZERO, rgb(bg));
            }
        }
        // Text, in runs of plain ASCII with one style so glyphs stay on the grid.
        let mut run = String::new();
        let mut run_start = 0;
        let mut run_cell: Option<&sshrr_term::ScreenCell> = None;
        for (col, cell) in line.iter().enumerate() {
            let plain = cell.c.is_ascii() && !cell.wide && cell.combining.is_none() && !cell.spacer;
            let same = run_cell.is_some_and(|r| r.fg == cell.fg && r.style == cell.style);
            if !plain || !same {
                if let Some(rc) = run_cell.take() {
                    draw_run(&painter, grid, row, run_start, &run, rc, font);
                }
                run.clear();
            }
            if cell.spacer {
                continue;
            }
            if !plain {
                let mut text = cell.c.to_string();
                if let Some(marks) = &cell.combining {
                    text.extend(marks.iter());
                }
                draw_run(&painter, grid, row, col, &text, cell, font);
                continue;
            }
            if run_cell.is_none() {
                run_cell = Some(cell);
                run_start = col;
            }
            run.push(cell.c);
        }
        if let Some(rc) = run_cell {
            draw_run(&painter, grid, row, run_start, &run, rc, font);
        }
    }

    if let Some(c) = screen.cursor.filter(|c| c.row < rows && c.col < cols && screen.display_offset == 0 && live) {
        let cell = screen.cell(c.row, c.col);
        let width = if cell.is_some_and(|x| x.wide) { 2 } else { 1 };
        let r = grid.cell_rect(c.row, c.col, width);
        let color = TOKENS.focus;
        match (c.shape, focused) {
            (CursorShape::Block, true) => {
                painter.rect_filled(r, CornerRadius::ZERO, color);
                if let Some(cell) = cell
                    && cell.c != ' '
                {
                    painter.text(r.min, egui::Align2::LEFT_TOP, cell.c, font.clone(), rgb(cell.bg));
                }
            }
            (CursorShape::Beam, _) => {
                painter.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), CornerRadius::ZERO, color);
            }
            (CursorShape::Underline, _) => {
                painter.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max), CornerRadius::ZERO, color);
            }
            _ => {
                painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, color), StrokeKind::Inside);
            }
        }
    }

    // Scrollback position.
    if screen.history > 0 && screen.display_offset > 0 {
        let total = (screen.history + screen.rows) as f32;
        let h = rect.height();
        let thumb_h = (screen.rows as f32 / total * h).max(24.0);
        let top = (screen.history - screen.display_offset) as f32 / total * (h - thumb_h);
        let thumb = Rect::from_min_size(pos2(rect.right() - 7.0, rect.top() + top), vec2(4.0, thumb_h));
        painter.rect_filled(thumb, CornerRadius::same(2), TOKENS.text_muted.gamma_multiply(0.7));
        let label = format!("{} lines up · Shift+End to return", screen.display_offset);
        let galley = painter.layout_no_wrap(label, FontId::proportional(12.0), TOKENS.text);
        let bubble = Rect::from_min_size(pos2(rect.right() - galley.size().x - 40.0, rect.top() + 10.0), galley.size() + vec2(20.0, 10.0));
        painter.rect_filled(bubble, CornerRadius::same(TOKENS.radius_md), TOKENS.bg_raised);
        painter.rect_stroke(bubble, CornerRadius::same(TOKENS.radius_md), Stroke::new(1.0, TOKENS.border_subtle), StrokeKind::Inside);
        painter.galley(bubble.min + vec2(10.0, 5.0), galley, TOKENS.text);
    }
}

fn draw_run(painter: &egui::Painter, grid: &Grid, row: usize, col: usize, text: &str, cell: &sshrr_term::ScreenCell, font: &FontId) {
    let width = text.chars().count().max(if cell.wide { 2 } else { 1 });
    let r = grid.cell_rect(row, col, width);
    let color = rgb(cell.fg);
    if !text.trim().is_empty() {
        if cell.style.italic {
            let mut job = egui::text::LayoutJob::default();
            job.append(text, 0.0, egui::TextFormat { font_id: font.clone(), color, italics: true, ..Default::default() });
            let galley = painter.layout_job(job);
            painter.galley(r.min, galley, color);
        } else {
            if cell.style.bold && crate::fonts::has_mono_bold() {
                let bold = FontId::new(font.size, egui::FontFamily::Name(crate::fonts::MONO_BOLD.into()));
                painter.text(r.min, egui::Align2::LEFT_TOP, text, bold, color);
            } else {
                painter.text(r.min, egui::Align2::LEFT_TOP, text, font.clone(), color);
                if cell.style.bold {
                    // No matching bold face: overstrike by a fraction of a pixel.
                    painter.text(r.min + vec2(0.6, 0.0), egui::Align2::LEFT_TOP, text, font.clone(), color);
                }
            }
        }
    }
    if cell.style.underline {
        let y = r.bottom() - 1.5;
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, color));
    }
    if cell.style.strikeout {
        let y = r.center().y;
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, color));
    }
}
