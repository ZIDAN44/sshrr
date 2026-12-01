//! sshrr-term: the terminal emulator behind each session tab.
//!
//! [`Terminal`] parses what the server prints (VT100/xterm escape sequences, via
//! `alacritty_terminal`) into a grid with scrollback, and [`Terminal::screen`] copies the
//! visible part out as resolved colours for the UI to paint. [`input`] turns keys, mouse
//! actions and pastes into bytes for the server. No UI toolkit types appear here.

pub mod input;
pub mod palette;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::event::{Event as AlacEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config, Term, TermMode, point_to_viewport, viewport_to_point};
use alacritty_terminal::vte::ansi::{Color, CursorShape as AlacCursorShape, NamedColor, Processor, StdSyncHandler};

pub use input::{Key, Mods, MouseAction, MouseButton, encode_focus, encode_key, encode_mouse, encode_paste, encode_text};
pub use palette::{Palette, Rgb};

/// Lines of scrollback kept per terminal.
pub const SCROLLBACK: usize = 10_000;

/// Something the terminal needs the host application to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermEvent {
    /// Reply to the server (cursor position reports, device attributes, colour queries).
    Write(Vec<u8>),
    /// The program set the window title; `None` resets it.
    Title(Option<String>),
    Bell,
    /// The program asked to copy text to the clipboard (OSC 52).
    Clipboard(String),
}

pub type TermEventSink = Arc<dyn Fn(TermEvent) + Send + Sync>;

/// Terminal modes the input encoders need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modes {
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub bracketed_paste: bool,
    pub mouse_click: bool,
    pub mouse_drag: bool,
    pub mouse_motion: bool,
    pub sgr_mouse: bool,
    pub alt_screen: bool,
    pub alternate_scroll: bool,
    pub focus_events: bool,
}

impl Modes {
    pub fn mouse_reporting(self) -> bool {
        self.mouse_click || self.mouse_drag || self.mouse_motion
    }

    fn from_term(m: TermMode) -> Self {
        Self {
            app_cursor: m.contains(TermMode::APP_CURSOR),
            app_keypad: m.contains(TermMode::APP_KEYPAD),
            bracketed_paste: m.contains(TermMode::BRACKETED_PASTE),
            mouse_click: m.contains(TermMode::MOUSE_REPORT_CLICK),
            mouse_drag: m.contains(TermMode::MOUSE_DRAG),
            mouse_motion: m.contains(TermMode::MOUSE_MOTION),
            sgr_mouse: m.contains(TermMode::SGR_MOUSE),
            alt_screen: m.contains(TermMode::ALT_SCREEN),
            alternate_scroll: m.contains(TermMode::ALTERNATE_SCROLL),
            focus_events: m.contains(TermMode::FOCUS_IN_OUT),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Beam,
    HollowBlock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
    pub shape: CursorShape,
}

/// Text attributes of one cell, after colours are resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

/// One visible cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCell {
    pub c: char,
    /// Combining marks drawn on top of `c`.
    pub combining: Option<Vec<char>>,
    pub fg: Rgb,
    pub bg: Rgb,
    pub style: CellStyle,
    /// Takes two columns (CJK, emoji). The next cell is its spacer.
    pub wide: bool,
    /// The right half of a wide character; draw nothing.
    pub spacer: bool,
}

/// The visible part of the terminal, ready to paint.
#[derive(Debug, Clone)]
pub struct Screen {
    pub cols: usize,
    pub rows: usize,
    /// `rows * cols` cells, row by row.
    pub cells: Vec<ScreenCell>,
    pub cursor: Option<Cursor>,
    /// Lines scrolled back from the bottom.
    pub display_offset: usize,
    /// Lines of scrollback available.
    pub history: usize,
    pub modes: Modes,
    pub background: Rgb,
}

impl Screen {
    pub fn cell(&self, row: usize, col: usize) -> Option<&ScreenCell> {
        self.cells.get(row * self.cols + col)
    }

    /// The text of one visible row, trailing spaces removed.
    pub fn row_text(&self, row: usize) -> String {
        let start = row * self.cols;
        let line: String = self.cells.get(start..start + self.cols).unwrap_or_default().iter().filter(|c| !c.spacer).map(|c| c.c).collect();
        line.trim_end().to_owned()
    }
}

#[derive(Clone)]
struct Listener {
    sink: TermEventSink,
    palette: Arc<Palette>,
    size: Arc<Mutex<WindowSize>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: AlacEvent) {
        let ev = match event {
            AlacEvent::PtyWrite(text) => TermEvent::Write(text.into_bytes()),
            AlacEvent::Title(t) => TermEvent::Title(Some(t)),
            AlacEvent::ResetTitle => TermEvent::Title(None),
            AlacEvent::Bell => TermEvent::Bell,
            AlacEvent::ClipboardStore(_, text) => TermEvent::Clipboard(text),
            AlacEvent::ColorRequest(index, format) => {
                let rgb = palette_color(&self.palette, index);
                TermEvent::Write(format(alacritty_terminal::vte::ansi::Rgb { r: rgb.r, g: rgb.g, b: rgb.b }).into_bytes())
            }
            AlacEvent::TextAreaSizeRequest(format) => {
                let size = self.size.lock().map(|s| *s).unwrap_or(WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 });
                TermEvent::Write(format(size).into_bytes())
            }
            // Reading the clipboard from the server (OSC 52 query) is refused: a remote program
            // should not be able to read what the user copied elsewhere.
            AlacEvent::ClipboardLoad(..) => return,
            _ => return,
        };
        (self.sink)(ev);
    }
}

/// Default colour for a 0..=268 colour slot (used to answer OSC 4/10/11 queries).
fn palette_color(p: &Palette, index: usize) -> Rgb {
    match index {
        0..=255 => p.indexed(index as u8),
        i if i == NamedColor::Foreground as usize => p.foreground,
        i if i == NamedColor::Background as usize => p.background,
        i if i == NamedColor::Cursor as usize => p.cursor,
        _ => p.foreground,
    }
}

#[derive(Debug, Clone, Copy)]
struct TermSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// A terminal: grid, scrollback, modes and selection.
pub struct Terminal {
    term: Term<Listener>,
    parser: Processor<StdSyncHandler>,
    palette: Arc<Palette>,
    size: Arc<Mutex<WindowSize>>,
}

impl Terminal {
    pub fn new(cols: usize, rows: usize, palette: Palette, sink: TermEventSink) -> Self {
        let palette = Arc::new(palette);
        let size = Arc::new(Mutex::new(WindowSize { num_lines: rows as u16, num_cols: cols as u16, cell_width: 8, cell_height: 16 }));
        let listener = Listener { sink, palette: palette.clone(), size: size.clone() };
        let config = Config { scrolling_history: SCROLLBACK, ..Config::default() };
        let dims = TermSize { cols: cols.max(2), rows: rows.max(1) };
        Self { term: Term::new(config, &dims, listener), parser: Processor::new(), palette, size }
    }

    /// Feed bytes printed by the server.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    /// Flush a synchronized update (DEC mode 2026) whose time ran out. Call once per frame.
    /// Returns when it next needs calling, if a synchronized update is still open.
    pub fn tick(&mut self) -> Option<Instant> {
        let deadline = self.parser.sync_timeout().sync_timeout()?;
        if Instant::now() >= deadline {
            self.parser.stop_sync(&mut self.term);
            return None;
        }
        Some(deadline)
    }

    pub fn cols(&self) -> usize {
        self.term.columns()
    }

    pub fn rows(&self) -> usize {
        self.term.screen_lines()
    }

    /// Resize the grid. Returns `true` when the column or row count changed (so the server
    /// must be told).
    pub fn resize(&mut self, cols: usize, rows: usize, cell_width: u16, cell_height: u16) -> bool {
        let (cols, rows) = (cols.max(2), rows.max(1));
        if let Ok(mut s) = self.size.lock() {
            *s = WindowSize { num_lines: rows as u16, num_cols: cols as u16, cell_width, cell_height };
        }
        if cols == self.cols() && rows == self.rows() {
            return false;
        }
        self.term.resize(TermSize { cols, rows });
        true
    }

    pub fn modes(&self) -> Modes {
        Modes::from_term(*self.term.mode())
    }

    /// Scroll the view by `lines` (positive = towards older output).
    pub fn scroll(&mut self, lines: i32) {
        self.term.scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_page(&mut self, up: bool) {
        self.term.scroll_display(if up { Scroll::PageUp } else { Scroll::PageDown });
    }

    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    pub fn history(&self) -> usize {
        self.term.grid().history_size()
    }

    fn point(&self, row: usize, col: usize) -> Point {
        let col = col.min(self.cols().saturating_sub(1));
        let row = row.min(self.rows().saturating_sub(1));
        viewport_to_point(self.display_offset(), Point::new(row, Column(col)))
    }

    /// Start selecting at a visible cell. `right_half` says which half of the cell was hit.
    pub fn select_start(&mut self, row: usize, col: usize, right_half: bool, kind: SelectKind) {
        let ty = match kind {
            SelectKind::Simple => SelectionType::Simple,
            SelectKind::Block => SelectionType::Block,
            SelectKind::Word => SelectionType::Semantic,
            SelectKind::Line => SelectionType::Lines,
        };
        let side = if right_half { Side::Right } else { Side::Left };
        self.term.selection = Some(Selection::new(ty, self.point(row, col), side));
    }

    pub fn select_update(&mut self, row: usize, col: usize, right_half: bool) {
        let point = self.point(row, col);
        let side = if right_half { Side::Right } else { Side::Left };
        if let Some(sel) = self.term.selection.as_mut() {
            sel.update(point, side);
        }
    }

    pub fn select_all(&mut self) {
        let top = Point::new(Line(-(self.history() as i32)), Column(0));
        let bottom = Point::new(Line(self.rows() as i32 - 1), Column(self.cols().saturating_sub(1)));
        let mut sel = Selection::new(SelectionType::Simple, top, Side::Left);
        sel.update(bottom, Side::Right);
        self.term.selection = Some(sel);
    }

    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    pub fn has_selection(&self) -> bool {
        self.term.selection.as_ref().is_some_and(|s| !s.is_empty())
    }

    /// The selected text, if anything is selected.
    pub fn selection_text(&self) -> Option<String> {
        self.term.selection_to_string().filter(|s| !s.is_empty())
    }

    /// Copy the visible screen out with colours resolved.
    pub fn screen(&self) -> Screen {
        let content = self.term.renderable_content();
        let cols = self.cols();
        let rows = self.rows();
        let p = &*self.palette;
        let blank =
            ScreenCell { c: ' ', combining: None, fg: p.foreground, bg: p.background, style: CellStyle::default(), wide: false, spacer: false };
        let mut cells = vec![blank; cols * rows];
        let offset = content.display_offset;
        let selection = content.selection;
        for indexed in content.display_iter {
            let Some(vp) = point_to_viewport(offset, indexed.point) else { continue };
            if vp.line >= rows || vp.column.0 >= cols {
                continue;
            }
            let cell = indexed.cell;
            let flags = cell.flags;
            let mut fg = resolve(cell.fg, content.colors, p, flags.intersects(Flags::BOLD), true);
            let mut bg = resolve(cell.bg, content.colors, p, false, false);
            if flags.contains(Flags::DIM) {
                fg = fg.dim();
            }
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            if selection.is_some_and(|s| s.contains(indexed.point)) {
                fg = p.selection_fg;
                bg = p.selection_bg;
            }
            cells[vp.line * cols + vp.column.0] = ScreenCell {
                c: cell.c,
                combining: cell.zerowidth().map(<[char]>::to_vec),
                fg,
                bg,
                style: CellStyle {
                    bold: flags.contains(Flags::BOLD),
                    italic: flags.contains(Flags::ITALIC),
                    underline: flags.intersects(Flags::ALL_UNDERLINES),
                    strikeout: flags.contains(Flags::STRIKEOUT),
                },
                wide: flags.contains(Flags::WIDE_CHAR),
                spacer: flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER),
            };
        }
        let cursor = (content.cursor.shape != AlacCursorShape::Hidden)
            .then(|| point_to_viewport(offset, content.cursor.point))
            .flatten()
            .filter(|vp| vp.line < rows)
            .map(|vp| Cursor {
                row: vp.line,
                col: vp.column.0.min(cols.saturating_sub(1)),
                shape: match content.cursor.shape {
                    AlacCursorShape::Underline => CursorShape::Underline,
                    AlacCursorShape::Beam => CursorShape::Beam,
                    AlacCursorShape::HollowBlock => CursorShape::HollowBlock,
                    _ => CursorShape::Block,
                },
            });
        let background = content.colors[NamedColor::Background].map(|c| Rgb::new(c.r, c.g, c.b)).unwrap_or(p.background);
        Screen { cols, rows, cells, cursor, display_offset: offset, history: self.history(), modes: Modes::from_term(content.mode), background }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectKind {
    Simple,
    Block,
    Word,
    Line,
}

/// Resolve a cell colour. Bold text in one of the 8 basic colours is drawn bright, as most
/// terminals do.
fn resolve(color: Color, overrides: &Colors, p: &Palette, bold: bool, is_fg: bool) -> Rgb {
    let from = |c: alacritty_terminal::vte::ansi::Rgb| Rgb::new(c.r, c.g, c.b);
    match color {
        Color::Spec(c) => from(c),
        Color::Indexed(i) => {
            let i = if bold && is_fg && i < 8 { i + 8 } else { i };
            overrides[usize::from(i)].map(from).unwrap_or_else(|| p.indexed(i))
        }
        Color::Named(n) => {
            let idx = n as usize;
            let idx = if bold && is_fg && idx < 8 { idx + 8 } else { idx };
            if let Some(c) = overrides[idx] {
                return from(c);
            }
            match idx {
                0..=15 => p.ansi[idx],
                i if i == NamedColor::Foreground as usize || i == NamedColor::BrightForeground as usize => p.foreground,
                i if i == NamedColor::Background as usize => p.background,
                i if i == NamedColor::Cursor as usize => p.cursor,
                i if i == NamedColor::DimForeground as usize => p.foreground.dim(),
                // Dim black..white sit right after Cursor.
                i if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) => p.ansi[i - NamedColor::DimBlack as usize].dim(),
                _ => p.foreground,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(cols: usize, rows: usize) -> (Terminal, Arc<Mutex<Vec<TermEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let e2 = events.clone();
        let t = Terminal::new(cols, rows, Palette::default(), Arc::new(move |ev| e2.lock().expect("lock").push(ev)));
        (t, events)
    }

    #[test]
    fn printed_text_and_colours_land_in_the_grid() {
        let (mut t, _) = term(20, 3);
        t.feed(b"hi \x1b[31mred\x1b[0m");
        let s = t.screen();
        assert_eq!(s.row_text(0), "hi red");
        assert_ne!(s.cell(0, 3).expect("cell").fg, s.cell(0, 0).expect("cell").fg, "red text differs from default");
    }

    #[test]
    fn cursor_position_queries_are_answered_to_the_server() {
        let (mut t, events) = term(20, 5);
        t.feed(b"\x1b[3;4H\x1b[6n");
        assert!(events.lock().expect("lock").contains(&TermEvent::Write(b"\x1b[3;4R".to_vec())));
    }

    #[test]
    fn the_alternate_screen_is_left_without_touching_the_main_one() {
        let (mut t, _) = term(20, 3);
        t.feed(b"main");
        t.feed(b"\x1b[?1049h\x1b[2J\x1b[Hvim");
        assert!(t.modes().alt_screen);
        assert_eq!(t.screen().row_text(0), "vim");
        t.feed(b"\x1b[?1049l");
        assert_eq!(t.screen().row_text(0), "main");
    }

    #[test]
    fn output_beyond_the_screen_goes_to_scrollback() {
        let (mut t, _) = term(10, 3);
        for i in 0..10 {
            t.feed(format!("line{i}\r\n").as_bytes());
        }
        assert!(t.history() > 0);
        t.scroll(3);
        assert_eq!(t.screen().display_offset, 3);
        assert_ne!(t.screen().row_text(0), "line7");
        t.scroll_to_bottom();
        assert_eq!(t.screen().display_offset, 0);
    }

    #[test]
    fn a_selection_copies_the_selected_text() {
        let (mut t, _) = term(20, 2);
        t.feed(b"hello world");
        t.select_start(0, 6, false, SelectKind::Simple);
        t.select_update(0, 10, true);
        assert_eq!(t.selection_text().as_deref(), Some("world"));
        t.clear_selection();
        assert!(!t.has_selection());
    }

    #[test]
    fn resizing_reflows_and_reports_change_once() {
        let (mut t, _) = term(10, 3);
        assert!(t.resize(20, 5, 8, 16));
        assert!(!t.resize(20, 5, 8, 16));
        assert_eq!((t.cols(), t.rows()), (20, 5));
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let (mut t, _) = term(10, 2);
        t.feed("漢x".as_bytes());
        let s = t.screen();
        assert!(s.cell(0, 0).expect("cell").wide);
        assert!(s.cell(0, 1).expect("cell").spacer);
        assert_eq!(s.cell(0, 2).expect("cell").c, 'x');
    }

    #[test]
    fn the_window_title_is_reported() {
        let (mut t, events) = term(10, 2);
        t.feed(b"\x1b]0;user@box: ~\x07");
        assert!(events.lock().expect("lock").contains(&TermEvent::Title(Some("user@box: ~".into()))));
    }
}
