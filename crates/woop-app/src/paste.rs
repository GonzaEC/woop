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

/// Height of the question without its text, and of what is around it.
const CHROME: f32 = 180.0;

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
    /// When it was first drawn.
    seen: Option<Instant>,
}

/// Runs of spaces longer than this are shown as their number.
const MAX_SPACES: usize = 8;

/// Characters and lines that surely fit without scrolling.
const FITS: (usize, usize) = (48, 12);

/// A line as it is shown. What could make it read differently from what it
/// is (characters that are invisible or look like others, tabs, which are
/// keys, and spaces that push the rest away) is shown by its name.
fn shown_line(source: &str) -> String {
    let mut line = String::new();
    let mut spaces = 0;
    for ch in source.chars().chain(['\0']) {
        if ch == ' ' {
            spaces += 1;
            continue;
        }
        if spaces > MAX_SPACES {
            line.push_str(&format!("<{spaces} spaces>"));
        } else {
            line.extend(std::iter::repeat_n(' ', spaces));
        }
        spaces = 0;
        match ch {
            '\0' => {}
            '\t' => line.push_str("<Tab>"),
            '!'..='~' => line.push(ch),
            // Signs that a code page turns into control characters.
            '\u{a7}' | '\u{b6}' => line.push_str(&format!("<U+{:04X}>", u32::from(ch))),
            // Letters with accents.
            '\u{a1}'..='\u{24f}' if !completion::is_deceptive(ch) => line.push(ch),
            _ => line.push_str(&format!("<U+{:04X}>", u32::from(ch))),
        }
    }
    line
}

impl Ask {
    /// The question for `text`, pasted into `pane`.
    pub fn new(pane: u64, text: String) -> Self {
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
            let length = source.chars().count();
            let part: String = source.chars().take(room).collect();
            cut |= length > room;
            room = room.saturating_sub(length);
            shown.push(shown_line(&part));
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
            seen: None,
        }
    }

    /// It is on the screen.
    pub fn seen(&mut self, now: Instant) {
        self.seen.get_or_insert(now);
    }

    /// Whether it waits to be drawn.
    pub fn is_unseen(&self) -> bool {
        self.seen.is_none()
    }

    /// The user looks at it again: the time to read it starts over.
    pub fn look_again(&mut self) {
        self.seen = None;
    }

    /// Whether there was time to read it.
    pub fn may_accept(&self, now: Instant) -> bool {
        self.seen
            .is_some_and(|seen| now.saturating_duration_since(seen) >= TOO_SOON)
    }

    /// Whether part of it may be below what is in view.
    fn scrolls(&self) -> bool {
        let rows = |line: &String| line.chars().count() / FITS.0 + 1;
        self.shown.iter().map(rows).sum::<usize>() > FITS.1
    }

    /// A key was pressed. `repeat` if it is held down.
    pub fn key(&self, key: &Key, repeat: bool, now: Instant) -> Outcome {
        match key {
            Key::Named(Named::Escape) => Outcome::Cancel,
            Key::Named(Named::Enter) if !repeat && self.may_accept(now) => Outcome::Paste,
            _ => Outcome::Stay,
        }
    }

    /// The question; `there` unless the session ended. `height` is that of
    /// the window: the buttons always have room.
    pub fn view(
        &self,
        font: Font,
        there: bool,
        height: f32,
        style: ui::Style,
    ) -> Element<'_, Message> {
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
        let body = container(body).max_height((height - CHROME).clamp(40.0, 320.0));
        let choice = |name: &'static str, color, message| {
            button(ui::label(name, ui::TEXT, color))
                .on_press(message)
                .padding([6.0, 12.0])
                .style(ui::row_style(style, true))
        };
        let hint = if self.scrolls() {
            ui::label("There is more: scroll to read it", ui::SMALL, style.warning)
        } else {
            ui::label("Enter pastes \u{b7} Escape cancels", ui::SMALL, style.muted)
        };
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
        Ask::new(1, text.to_owned())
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
    fn nothing_reads_as_something_else() {
        assert_eq!(ask("rm fo\t\n").shown, ["rm fo<Tab>"]);
        assert_eq!(ask("a  b\n").shown, ["a  b"]);
        let pushed = format!("ls{}; rm x  \n", " ".repeat(3_000));
        assert_eq!(ask(&pushed).shown, ["ls<3000 spaces>; rm x  "]);
        assert_eq!(ask("\u{a7}\u{b6}\n").shown, ["<U+00A7><U+00B6>"]);
        assert!(!ask("ls\nls\n").scrolls());
        assert!(ask(&"x".repeat(1_000)).scrolls());
        assert!(ask(&"x\n".repeat(20)).scrolls());
    }

    #[test]
    fn the_buttons_have_room_in_the_smallest_window() {
        use iced::advanced::renderer::Headless;
        use iced::advanced::{layout, widget::Tree};
        let renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
            Font::MONOSPACE,
            iced::Pixels(14.0),
            Some("tiny-skia"),
        ))
        .expect("software renderer");
        let long = "x\n".repeat(30);
        for text in ["ls\n", long.as_str()] {
            let asked = ask(text);
            for (width, height) in [(480.0, 320.0), (1100.0, 700.0)] {
                let style = ui::Style::from(&crate::theme::Palette::default());
                let mut view = asked.view(Font::MONOSPACE, true, height, style);
                let mut tree = Tree::new(&view);
                // Less the edges and the place of the panel in the window.
                let room = iced::Size::new(width - 32.0, height - 48.0);
                let limits = layout::Limits::new(iced::Size::ZERO, room);
                let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
                let parts = node.children()[0].children();
                let foot = parts.last().expect("foot").bounds();
                assert!(foot.height > 40.0, "{foot:?} in {height}");
                assert!(foot.y + foot.height <= room.height, "{foot:?}");
                assert!(parts[2].bounds().height >= 20.0, "text in {height}");
            }
        }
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
        let mut asked = ask("ls\n");
        let opened = Instant::now();
        assert!(!asked.may_accept(opened + TOO_SOON), "not drawn yet");
        asked.seen(opened);
        let enter = Key::Named(Named::Enter);
        let soon = opened + TOO_SOON - Duration::from_millis(1);
        let later = opened + TOO_SOON;
        assert_eq!(asked.key(&enter, false, soon), Outcome::Stay);
        assert_eq!(asked.key(&enter, true, later), Outcome::Stay);
        assert_eq!(asked.key(&enter, false, later), Outcome::Paste);
        let escape = Key::Named(Named::Escape);
        assert_eq!(asked.key(&escape, false, opened), Outcome::Cancel);
        let other = Key::Character("y".into());
        assert_eq!(asked.key(&other, false, later), Outcome::Stay);
    }
}
