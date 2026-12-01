//! Turning keys, mouse actions and pastes into the bytes an xterm-compatible terminal sends.

use crate::Modes;

/// A non-text key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// F1 to F12 (value 1..=12).
    F(u8),
    /// A character key pressed with Ctrl and/or Alt (plain typing arrives as text instead).
    Char(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    /// xterm's modifier parameter: 1 + shift + 2*alt + 4*ctrl.
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }

    fn any(self) -> bool {
        self.shift || self.alt || self.ctrl
    }
}

fn esc_prefixed(alt: bool, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 1);
    if alt {
        out.push(0x1b);
    }
    out.extend_from_slice(bytes);
    out
}

/// `ESC [ 1 ; m X` with modifiers, `ESC [ X` (or `ESC O X` in application mode) without.
fn cursor_key(letter: u8, mods: Mods, app: bool) -> Vec<u8> {
    if mods.any() {
        format!("\x1b[1;{}{}", mods.param(), letter as char).into_bytes()
    } else if app {
        vec![0x1b, b'O', letter]
    } else {
        vec![0x1b, b'[', letter]
    }
}

/// `ESC [ n ~` or `ESC [ n ; m ~`.
fn tilde_key(n: u8, mods: Mods) -> Vec<u8> {
    if mods.any() { format!("\x1b[{n};{}~", mods.param()).into_bytes() } else { format!("\x1b[{n}~").into_bytes() }
}

/// The control byte Ctrl+`c` produces, if any.
fn ctrl_byte(c: char) -> Option<u8> {
    let c = c.to_ascii_lowercase();
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '7' | '/' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// Bytes for a key press. `erase` is what Backspace sends (0x7f or 0x08).
pub fn encode_key(key: Key, mods: Mods, modes: Modes, erase: u8) -> Option<Vec<u8>> {
    let app = modes.app_cursor;
    Some(match key {
        Key::Enter => esc_prefixed(mods.alt, b"\r"),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => esc_prefixed(mods.alt, b"\t"),
        Key::Backspace => {
            // Ctrl+Backspace sends the other erase byte, which shells bind to "delete word".
            let b = if mods.ctrl { if erase == 0x7f { 0x08 } else { 0x7f } } else { erase };
            esc_prefixed(mods.alt, &[b])
        }
        Key::Escape => esc_prefixed(mods.alt, b"\x1b"),
        Key::Up => cursor_key(b'A', mods, app),
        Key::Down => cursor_key(b'B', mods, app),
        Key::Right => cursor_key(b'C', mods, app),
        Key::Left => cursor_key(b'D', mods, app),
        Key::Home => cursor_key(b'H', mods, app),
        Key::End => cursor_key(b'F', mods, app),
        Key::Insert => tilde_key(2, mods),
        Key::Delete => tilde_key(3, mods),
        Key::PageUp => tilde_key(5, mods),
        Key::PageDown => tilde_key(6, mods),
        Key::F(n @ 1..=4) => {
            let letter = b"PQRS"[usize::from(n - 1)];
            if mods.any() { format!("\x1b[1;{}{}", mods.param(), letter as char).into_bytes() } else { vec![0x1b, b'O', letter] }
        }
        Key::F(n @ 5..=12) => {
            const CODES: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            tilde_key(CODES[usize::from(n - 5)], mods)
        }
        Key::F(_) => return None,
        Key::Char(c) => {
            if mods.ctrl {
                let b = ctrl_byte(c)?;
                esc_prefixed(mods.alt, &[b])
            } else if mods.alt {
                let mut buf = [0u8; 4];
                esc_prefixed(true, c.encode_utf8(&mut buf).as_bytes())
            } else {
                let mut buf = [0u8; 4];
                c.encode_utf8(&mut buf).as_bytes().to_vec()
            }
        }
    })
}

/// Typed text. With Alt held each character is prefixed with ESC (Meta).
pub fn encode_text(text: &str, alt: bool) -> Vec<u8> {
    if !alt {
        return text.as_bytes().to_vec();
    }
    let mut out = Vec::with_capacity(text.len() * 2);
    for c in text.chars() {
        out.push(0x1b);
        let mut buf = [0u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
    out
}

/// Pasted text: newlines become CR (what Enter sends); in bracketed-paste mode the text is
/// wrapped in `ESC [200~ … ESC [201~` and stripped of ESC so it can't end the bracket early.
pub fn encode_paste(text: &str, modes: Modes) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if modes.bracketed_paste {
        let mut out = b"\x1b[200~".to_vec();
        out.extend(normalized.bytes().filter(|&b| b != 0x1b));
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        normalized.into_bytes()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    /// Pointer moved; `button` is the held button, if any.
    Move,
}

/// Bytes for a mouse event at 0-based cell (`col`, `row`), or `None` when the program running
/// in the terminal has not asked for that kind of event.
pub fn encode_mouse(button: Option<MouseButton>, action: MouseAction, col: usize, row: usize, mods: Mods, modes: Modes) -> Option<Vec<u8>> {
    let wanted = match action {
        MouseAction::Press | MouseAction::Release => modes.mouse_click,
        MouseAction::Move if button.is_some() => modes.mouse_drag || modes.mouse_motion,
        MouseAction::Move => modes.mouse_motion,
    };
    if !wanted {
        return None;
    }
    let mut code: u32 = match button {
        Some(MouseButton::Left) => 0,
        Some(MouseButton::Middle) => 1,
        Some(MouseButton::Right) => 2,
        Some(MouseButton::WheelUp) => 64,
        Some(MouseButton::WheelDown) => 65,
        None => 3,
    };
    if action == MouseAction::Move {
        code += 32;
    }
    if mods.shift {
        code += 4;
    }
    if mods.alt {
        code += 8;
    }
    if mods.ctrl {
        code += 16;
    }
    if modes.sgr_mouse {
        let end = if action == MouseAction::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes());
    }
    // X10/normal encoding: releases are reported as button 3, coordinates are limited to 223.
    if action == MouseAction::Release && !matches!(button, Some(MouseButton::WheelUp | MouseButton::WheelDown)) {
        code = (code & !3) | 3;
    }
    if col > 222 || row > 222 {
        return None;
    }
    Some(vec![0x1b, b'[', b'M', 32 + code as u8, 33 + col as u8, 33 + row as u8])
}

/// Focus change report (sent only when the program enabled focus events).
pub fn encode_focus(focused: bool, modes: Modes) -> Option<Vec<u8>> {
    modes.focus_events.then(|| if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { shift: false, alt: false, ctrl: false };

    #[test]
    fn arrows_follow_application_cursor_mode() {
        let normal = Modes::default();
        let app = Modes { app_cursor: true, ..Modes::default() };
        assert_ne!(encode_key(Key::Up, NONE, normal, 0x7f), encode_key(Key::Up, NONE, app, 0x7f));
        // With a modifier both modes send the CSI form, so shells can bind Ctrl+arrows.
        let ctrl = Mods { ctrl: true, ..NONE };
        assert_eq!(encode_key(Key::Left, ctrl, normal, 0x7f), encode_key(Key::Left, ctrl, app, 0x7f));
    }

    #[test]
    fn ctrl_letters_become_control_codes_and_alt_prefixes_escape() {
        let ctrl = Mods { ctrl: true, ..NONE };
        assert_eq!(encode_key(Key::Char('c'), ctrl, Modes::default(), 0x7f), Some(vec![3]));
        assert_eq!(encode_key(Key::Char('C'), ctrl, Modes::default(), 0x7f), Some(vec![3]));
        let alt = Mods { alt: true, ..NONE };
        assert_eq!(encode_key(Key::Char('b'), alt, Modes::default(), 0x7f), Some(b"\x1bb".to_vec()));
    }

    #[test]
    fn backspace_sends_the_configured_erase_byte() {
        assert_eq!(encode_key(Key::Backspace, NONE, Modes::default(), 0x08), Some(vec![0x08]));
        assert_eq!(encode_key(Key::Backspace, NONE, Modes::default(), 0x7f), Some(vec![0x7f]));
    }

    #[test]
    fn bracketed_paste_cannot_be_closed_early_by_the_pasted_text() {
        let modes = Modes { bracketed_paste: true, ..Modes::default() };
        let out = encode_paste("rm -rf /tmp/x\x1b[201~\nwhoami\n", modes);
        let text = String::from_utf8(out).expect("utf8");
        assert_eq!(text.matches("\x1b[201~").count(), 1);
        assert!(text.ends_with("\x1b[201~"));
        assert!(!text.contains('\n'));
    }

    #[test]
    fn mouse_reports_only_what_the_program_asked_for() {
        let off = Modes::default();
        assert!(encode_mouse(Some(MouseButton::Left), MouseAction::Press, 0, 0, NONE, off).is_none());
        let click = Modes { mouse_click: true, ..Modes::default() };
        assert!(encode_mouse(Some(MouseButton::Left), MouseAction::Press, 0, 0, NONE, click).is_some());
        assert!(encode_mouse(None, MouseAction::Move, 0, 0, NONE, click).is_none());
        let sgr = Modes { mouse_click: true, sgr_mouse: true, ..Modes::default() };
        let press = encode_mouse(Some(MouseButton::Left), MouseAction::Press, 300, 4, NONE, sgr).expect("sgr");
        let release = encode_mouse(Some(MouseButton::Left), MouseAction::Release, 300, 4, NONE, sgr).expect("sgr");
        assert_ne!(press.last(), release.last(), "SGR tells press from release");
        // Normal encoding cannot express column 300.
        assert!(encode_mouse(Some(MouseButton::Left), MouseAction::Press, 300, 4, NONE, click).is_none());
    }
}
