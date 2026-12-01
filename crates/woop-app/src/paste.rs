//! Asking before text is pasted into a program that would take each of its
//! lines as if it were typed, and run them (ADR 0049).

use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Element, Font, Length, alignment};
use std::time::{Duration, Instant};
use woop_term::{TerminalMode, input};

use crate::{Message, completion, ui};

/// Most lines shown.
const MAX_LINES: usize = 200;

/// Most characters shown, in all the lines.
const MAX_CHARS: usize = 8_000;

/// Enter does nothing this soon after the question opens: who pastes and
/// presses Enter at once has not read it.
const TOO_SOON: Duration = Duration::from_millis(500);

/// What a key press leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The question stays.
    Stay,
    /// Nothing is pasted.
    Cancel,
    /// The text is pasted.
    Paste,
}

/// The open question.
#[derive(Debug)]
pub struct Ask {
    /// The pane it was pasted into.
    pub pane: u64,
    /// What was pasted.
    pub text: String,
    /// The first lines, as they are shown.
    shown: Vec<String>,
    /// Lines in all.
    lines: usize,
    /// Part of the text is not shown.
    cut: bool,
    opened: Instant,
}

/// A character as it is shown: those that could make the text read
/// differently from what it is, by their number.
fn push_shown(line: &mut String, ch: char) {
    match ch {
        '\t' => line.push_str("    "),
        ' '..='~' => line.push(ch),
        // Letters with accents.
        '\u{a1}'..='\u{24f}' if !completion::is_deceptive(ch) => line.push(ch),
        _ => line.push_str(&format!("<U+{:04X}>", u32::from(ch))),
    }
}

impl Ask {
    /// The question for `text`, pasted into `pane`.
    pub fn new(pane: u64, text: String, now: Instant) -> Self {
        // What would be sent, not what was copied.
        let plain = TerminalMode {
            bracketed_paste: false,
            ..TerminalMode::default()
        };
        let sent = input::encode_paste(&text, plain);
        let sent = String::from_utf8_lossy(&sent);
        let body = sent.strip_suffix('\r').unwrap_or(&sent);
        let lines = body.split('\r').count();
        let mut room = MAX_CHARS;
        let mut cut = lines > MAX_LINES;
        let mut shown = Vec::new();
        for source in body.split('\r').take(MAX_LINES) {
            let mut line = String::new();
            for ch in source.chars() {
                if room == 0 {
                    cut = true;
                    break;
                }
                room -= 1;
                push_shown(&mut line, ch);
            }
            shown.push(line);
            if room == 0 {
                cut |= shown.len() < lines;
                break;
            }
        }
        Self {
            pane,
            text,
            shown,
            lines,
            cut,
            opened: now,
        }
    }

    /// A key was pressed. `repeat` if it is held down.
    pub fn key(&self, key: &Key, repeat: bool, now: Instant) -> Outcome {
        match key {
            Key::Named(Named::Escape) => Outcome::Cancel,
            Key::Named(Named::Enter)
                if !repeat && now.saturating_duration_since(self.opened) >= TOO_SOON =>
            {
                Outcome::Paste
            }
            _ => Outcome::Stay,
        }
    }

    /// The question; `there` unless the session ended.
    pub fn view(&self, font: Font, there: bool, style: ui::Style) -> Element<'_, Message> {
        let title = if !there {
            "The session ended".to_owned()
        } else if self.lines == 1 {
            "Paste a line that may run at once?".to_owned()
        } else {
            format!("Paste {} lines that may run at once?", self.lines)
        };
        let why = ui::label(
            "This program does not say that it tells pasted text from keys.",
            ui::SMALL,
            style.muted,
        );
        let head = container(column![ui::title(title, style.text), why].spacing(4))
            .width(Length::Fill)
            .padding([13.0, 16.0]);
        let divider = || {
            container(iced::widget::Space::new())
                .width(Length::Fill)
                .height(1)
                .style(ui::fill(style.line))
        };
        let code = |value: String, color| text(value).font(font).size(ui::TEXT).color(color);
        let mut lines = column![].spacing(2);
        for (index, line) in self.shown.iter().enumerate() {
            let number = container(code(format!("{}", index + 1), style.muted)).width(32);
            // Wrapped, so that nothing is hidden past the edge.
            let line = code(line.clone(), style.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Length::Fill);
            lines = lines.push(row![number, line]);
        }
        if self.cut {
            lines = lines.push(ui::label("The rest is not shown", ui::SMALL, style.warning));
        }
        let body = scrollable(container(lines).width(Length::Fill).padding([10.0, 16.0]))
            .direction(ui::scroll_down())
            .style(ui::scroll_style(style));
        let body = container(body).max_height(320.0);
        let choice = |name: &'static str, color, message| {
            button(ui::label(name, ui::TEXT, color))
                .on_press(message)
                .padding([6.0, 12.0])
                .style(ui::row_style(style, true))
        };
        let hint = ui::label("Enter pastes \u{b7} Escape cancels", ui::SMALL, style.muted);
        let mut foot = row![
            container(hint).width(Length::Fill),
            choice("Cancel", style.text, Message::PasteCancel),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center);
        if there {
            foot = foot.push(choice("Paste", style.warning, Message::PasteConfirm));
        }
        let foot = container(foot).padding([10.0, 16.0]);
        container(column![head, divider(), body, divider(), foot])
            .width(Length::Fixed(560.0))
            .clip(true)
            .style(ui::surface(style.card, style.line, ui::PANEL_RADIUS))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(text: &str) -> Ask {
        Ask::new(1, text.to_owned(), Instant::now())
    }

    #[test]
    fn what_is_shown_is_what_would_be_sent() {
        let shown = ask("ls\r\n\u{1b}[31mrm -rf x\n");
        assert_eq!(shown.shown, ["ls", "[31mrm -rf x"]);
        assert_eq!((shown.lines, shown.cut), (2, false));
        // Once the character between them is removed, they are one break.
        assert_eq!(ask("a\r\u{1b}\nb").shown, ["a", "b"]);
        assert_eq!(ask("a\n\nb").shown, ["a", "", "b"]);
        assert_eq!(ask("ls\n").lines, 1);
    }

    #[test]
    fn characters_that_mislead_are_shown_by_their_number() {
        assert_eq!(
            ask("caf\u{e9}\u{202e}\u{200b}\u{430}\u{ad}\n").shown,
            ["caf\u{e9}<U+202E><U+200B><U+0430><U+00AD>"]
        );
    }

    #[test]
    fn what_is_shown_is_bounded_and_says_so() {
        let many = ask(&"x\n".repeat(100_000));
        assert_eq!((many.shown.len(), many.lines), (MAX_LINES, 100_000));
        assert!(many.cut);
        let long = ask(&format!("{}\nrm", "y".repeat(MAX_CHARS * 2)));
        assert_eq!(long.shown.concat().len(), MAX_CHARS);
        assert!(long.cut && long.lines == 2);
        let exact = ask(&format!("{}\nrm", "y".repeat(MAX_CHARS)));
        assert!(exact.cut);
        assert!(!ask(&"x\n".repeat(MAX_LINES)).cut);
    }

    #[test]
    fn enter_pastes_only_if_pressed_after_there_was_time_to_read() {
        let asked = ask("ls\n");
        let enter = Key::Named(Named::Enter);
        let soon = asked.opened + TOO_SOON - Duration::from_millis(1);
        let later = asked.opened + TOO_SOON;
        assert_eq!(asked.key(&enter, false, soon), Outcome::Stay);
        assert_eq!(asked.key(&enter, true, later), Outcome::Stay);
        assert_eq!(asked.key(&enter, false, later), Outcome::Paste);
        let escape = Key::Named(Named::Escape);
        assert_eq!(asked.key(&escape, false, asked.opened), Outcome::Cancel);
        let other = Key::Character("y".into());
        assert_eq!(asked.key(&other, false, later), Outcome::Stay);
    }
}
