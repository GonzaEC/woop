//! Translation of keyboard input into the bytes a terminal application expects.

use crate::terminal::TerminalMode;

/// A key that produces a control sequence rather than plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Enter / Return.
    Enter,
    /// Backspace.
    Backspace,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Insert.
    Insert,
    /// Delete.
    Delete,
    /// Function key F1 to F12.
    F(u8),
    /// A character key, used when combined with Ctrl or Alt.
    Char(char),
}

/// Modifier keys held during a key press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub ctrl: bool,
    /// Alt / Option.
    pub alt: bool,
}

impl Modifiers {
    /// The xterm modifier parameter: 1 plus a bit per modifier.
    fn parameter(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
}

/// Encodes a key press, or returns `None` when the key produces no input
/// (the caller should then fall back to the text the key produced, if any).
pub fn encode_key(key: Key, modifiers: Modifiers, mode: TerminalMode) -> Option<Vec<u8>> {
    let alt_prefix = |bytes: &[u8]| {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        if modifiers.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(bytes);
        out
    };
    let parameter = modifiers.parameter();

    let bytes = match key {
        Key::Enter => alt_prefix(b"\r"),
        Key::Backspace if modifiers.ctrl => alt_prefix(b"\x08"),
        Key::Backspace => alt_prefix(b"\x7f"),
        Key::Tab if modifiers.shift => b"\x1b[Z".to_vec(),
        Key::Tab => alt_prefix(b"\t"),
        Key::Escape => alt_prefix(b"\x1b"),
        Key::Up => cursor_key(b'A', parameter, mode),
        Key::Down => cursor_key(b'B', parameter, mode),
        Key::Right => cursor_key(b'C', parameter, mode),
        Key::Left => cursor_key(b'D', parameter, mode),
        Key::Home => cursor_key(b'H', parameter, mode),
        Key::End => cursor_key(b'F', parameter, mode),
        Key::Insert => tilde_key(2, parameter),
        Key::Delete => tilde_key(3, parameter),
        Key::PageUp => tilde_key(5, parameter),
        Key::PageDown => tilde_key(6, parameter),
        Key::F(number @ 1..=4) => {
            let letter = b'P' + (number - 1);
            if parameter > 1 {
                format!("\x1b[1;{parameter}{}", char::from(letter)).into_bytes()
            } else {
                vec![0x1b, b'O', letter]
            }
        }
        Key::F(number @ 5..=12) => {
            let code = [15, 17, 18, 19, 20, 21, 23, 24][usize::from(number - 5)];
            tilde_key(code, parameter)
        }
        Key::F(_) => return None,
        Key::Char(ch) if modifiers.ctrl => alt_prefix(&[control_byte(ch)?]),
        Key::Char(ch) if modifiers.alt => {
            let mut buffer = [0u8; 4];
            alt_prefix(ch.encode_utf8(&mut buffer).as_bytes())
        }
        Key::Char(_) => return None,
    };
    Some(bytes)
}

/// Encodes pasted text, wrapping it in bracketed paste markers when the
/// application requested them.
///
/// Control characters other than tab and line breaks are removed: copied
/// text (for example from a web page) can hide escape sequences or keys
/// such as Ctrl+C, which would otherwise act as typed keys or end a
/// bracketed paste early.
pub fn encode_paste(text: &str, mode: TerminalMode) -> Vec<u8> {
    let text: String = text
        .chars()
        .filter(|&ch| !ch.is_control() || matches!(ch, '\t' | '\r' | '\n'))
        .collect();
    if mode.bracketed_paste {
        let mut out = Vec::with_capacity(text.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// Whether `ch` may act in an application even if it was not asked for: on
/// Windows, programs that read the console in an older code page are given
/// control characters for these, a carriage return and Escape among them.
fn acts(ch: char) -> bool {
    cfg!(windows)
        && matches!(
            ch,
            '\u{2190}'..='\u{2195}'
                | '\u{203c}'
                | '\u{21a8}'
                | '\u{221f}'
                | '\u{2302}'
                | '\u{25ac}'
                | '\u{25b2}'
                | '\u{25ba}'
                | '\u{25bc}'
                | '\u{25c4}'
                | '\u{25cb}'
                | '\u{25d8}'
                | '\u{25d9}'
                | '\u{263a}'..='\u{263c}'
                | '\u{2640}'
                | '\u{2642}'
                | '\u{2660}'
                | '\u{2663}'
                | '\u{2665}'
                | '\u{2666}'
                | '\u{266a}'
                | '\u{266b}'
        )
}

/// Whether pasting `text` would run it: it has line breaks, and the
/// application did not ask to be told what is pasted, so that each of them
/// reaches it as Enter does.
pub fn runs_when_pasted(text: &str, mode: TerminalMode) -> bool {
    !mode.bracketed_paste && text.contains(|ch| matches!(ch, '\r' | '\n') || acts(ch))
}

/// Encodes a command written in Woop's editor and submitted with Enter: the
/// text, sanitised and wrapped as a paste ([`encode_paste`]), followed by a
/// carriage return that runs it.
///
/// Shells that requested bracketed paste receive a multi-line command as
/// one command; others run each line in turn, as if it were typed.
pub fn encode_command(text: &str, mode: TerminalMode) -> Vec<u8> {
    let mut bytes = encode_text(text, mode);
    bytes.push(b'\r');
    bytes
}

/// Encodes text written in Woop's editor to be typed into the shell's own
/// line without running it, or `None` if it has several lines.
///
/// A line break would run part of the text unless the shell treats it as a
/// paste, and the bracketed paste mode cannot prove that: program output
/// can turn it on behind a shell that does not understand it.
pub fn encode_text_for_line(text: &str, mode: TerminalMode) -> Option<Vec<u8>> {
    if text.contains(['\r', '\n']) {
        return None;
    }
    Some(encode_text(text, mode))
}

/// Like [`encode_paste`], but empty text produces nothing, not even empty
/// bracketed paste markers.
fn encode_text(text: &str, mode: TerminalMode) -> Vec<u8> {
    if text.is_empty() {
        Vec::new()
    } else {
        // Typed, a tab would ask the shell to complete what comes before.
        // Not even as a paste: output can turn that mode on behind a shell
        // that does not know it.
        encode_paste(&text.replace('\t', "    "), mode)
    }
}

fn cursor_key(letter: u8, parameter: u8, mode: TerminalMode) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[1;{parameter}{}", char::from(letter)).into_bytes()
    } else if mode.app_cursor {
        vec![0x1b, b'O', letter]
    } else {
        vec![0x1b, b'[', letter]
    }
}

fn tilde_key(code: u8, parameter: u8) -> Vec<u8> {
    if parameter > 1 {
        format!("\x1b[{code};{parameter}~").into_bytes()
    } else {
        format!("\x1b[{code}~").into_bytes()
    }
}

fn control_byte(ch: char) -> Option<u8> {
    match ch.to_ascii_lowercase() {
        ch @ 'a'..='z' => Some(ch as u8 & 0x1f),
        '@' | ' ' | '2' => Some(0x00),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '7' | '/' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_of_a_command_never_ask_the_shell_to_complete() {
        let plain = TerminalMode::default();
        assert_eq!(encode_command("a\tb", plain), b"a    b\r");
        assert_eq!(
            encode_text_for_line("\tx", plain).as_deref(),
            Some(&b"    x"[..])
        );
        let bracketed = TerminalMode {
            bracketed_paste: true,
            ..plain
        };
        assert_eq!(
            encode_command("a\tb", bracketed),
            b"\x1b[200~a    b\x1b[201~\r"
        );
    }

    const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
    };
    const CTRL: Modifiers = Modifiers {
        shift: false,
        ctrl: true,
        alt: false,
    };
    const ALT: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: true,
    };

    fn normal() -> TerminalMode {
        TerminalMode::default()
    }

    fn encode(key: Key, modifiers: Modifiers) -> Vec<u8> {
        encode_key(key, modifiers, normal()).expect("key produces input")
    }

    #[test]
    fn basic_keys() {
        assert_eq!(encode(Key::Enter, NONE), b"\r");
        assert_eq!(encode(Key::Backspace, NONE), b"\x7f");
        assert_eq!(encode(Key::Tab, NONE), b"\t");
        assert_eq!(encode(Key::Escape, NONE), b"\x1b");
    }

    #[test]
    fn control_characters() {
        assert_eq!(encode(Key::Char('c'), CTRL), [0x03]);
        assert_eq!(encode(Key::Char('D'), CTRL), [0x04]);
        assert_eq!(encode(Key::Char('['), CTRL), [0x1b]);
        assert_eq!(encode_key(Key::Char('1'), CTRL, normal()), None);
    }

    #[test]
    fn alt_prefixes_escape() {
        assert_eq!(encode(Key::Char('b'), ALT), b"\x1bb");
        assert_eq!(encode(Key::Enter, ALT), b"\x1b\r");
    }

    #[test]
    fn plain_characters_are_left_to_text_input() {
        assert_eq!(encode_key(Key::Char('a'), NONE, normal()), None);
    }

    #[test]
    fn arrows_follow_cursor_mode() {
        assert_eq!(encode(Key::Up, NONE), b"\x1b[A");
        let app = TerminalMode {
            app_cursor: true,
            ..TerminalMode::default()
        };
        assert_eq!(
            encode_key(Key::Up, NONE, app).as_deref(),
            Some(&b"\x1bOA"[..])
        );
    }

    #[test]
    fn modified_arrows_use_parameters() {
        assert_eq!(encode(Key::Right, CTRL), b"\x1b[1;5C");
        let shift = Modifiers {
            shift: true,
            ..NONE
        };
        assert_eq!(encode(Key::Left, shift), b"\x1b[1;2D");
    }

    #[test]
    fn editing_and_function_keys() {
        assert_eq!(encode(Key::Delete, NONE), b"\x1b[3~");
        assert_eq!(encode(Key::PageUp, NONE), b"\x1b[5~");
        assert_eq!(encode(Key::F(1), NONE), b"\x1bOP");
        assert_eq!(encode(Key::F(5), NONE), b"\x1b[15~");
        assert_eq!(encode(Key::F(12), CTRL), b"\x1b[24;5~");
    }

    #[test]
    fn what_a_code_page_turns_into_control_characters_is_asked_about() {
        for ch in ['\u{25d9}', '\u{266a}', '\u{2190}', '\u{2665}'] {
            let text = format!("a{ch}b");
            assert_eq!(runs_when_pasted(&text, normal()), cfg!(windows), "{ch}");
        }
        assert!(!runs_when_pasted("caf\u{e9} \u{2022} \u{a7}", normal()));
    }

    #[test]
    fn paste_normalises_line_endings() {
        assert_eq!(encode_paste("a\r\nb\nc", normal()), b"a\rb\rc");
    }

    #[test]
    fn pasted_control_characters_are_removed() {
        // Text copied from a web page can hide keys: Ctrl+U clears the
        // line, ESC starts a key sequence, Ctrl+C interrupts.
        assert_eq!(
            encode_paste("echo safe\x15\x1b[A\x03\u{9b}\x7f\tok", normal()),
            b"echo safe[A\tok"
        );
    }

    #[test]
    fn bracketed_paste_wraps_and_sanitises() {
        let mode = TerminalMode {
            bracketed_paste: true,
            ..TerminalMode::default()
        };
        assert_eq!(
            encode_paste("ls\x1b[201~rm", mode),
            b"\x1b[200~ls[201~rm\x1b[201~"
        );
    }

    fn bracketed() -> TerminalMode {
        TerminalMode {
            bracketed_paste: true,
            ..TerminalMode::default()
        }
    }

    #[test]
    fn commands_end_with_a_carriage_return() {
        assert_eq!(encode_command("ls -la", normal()), b"ls -la\r");
        assert_eq!(encode_command("", normal()), b"\r");
        assert_eq!(encode_command("", bracketed()), b"\r");
        assert_eq!(
            encode_command("a\nb", bracketed()),
            b"\x1b[200~a\nb\x1b[201~\r"
        );
        assert_eq!(encode_command("a\r\nb", normal()), b"a\rb\r");
    }

    #[test]
    fn commands_cannot_carry_control_characters() {
        // Hidden keys or an early end of the bracketed paste must not reach
        // the shell, however the text got into the editor.
        assert_eq!(
            encode_command("echo\x03 x\x1b[201~\x15", bracketed()),
            b"\x1b[200~echo x[201~\x1b[201~\r"
        );
    }

    #[test]
    fn multi_line_text_is_never_typed_into_the_line() {
        assert_eq!(
            encode_text_for_line("git co", normal()).as_deref(),
            Some(&b"git co"[..])
        );
        assert_eq!(
            encode_text_for_line("", bracketed()).as_deref(),
            Some(&b""[..])
        );
        assert_eq!(encode_text_for_line("a\nb", normal()), None);
        assert_eq!(encode_text_for_line("a\rb", normal()), None);
        // Output can turn bracketed paste on behind a shell that ignores
        // it, so the mode does not make a line break safe.
        assert_eq!(encode_text_for_line("a\nb", bracketed()), None);
        assert_eq!(
            encode_text_for_line("git co", bracketed()).as_deref(),
            Some(&b"\x1b[200~git co\x1b[201~"[..])
        );
    }
}
