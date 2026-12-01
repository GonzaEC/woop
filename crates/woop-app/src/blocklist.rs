//! The list of a terminal's commands: find one by what it says, or only
//! among those that failed, and go to it (ADR 0042).
//!
//! What it shows is taken when it opens: output that arrives meanwhile
//! causes no work in it. Choosing a command moves the view and nothing else.

use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::widget::{button, column, container, row, text};
use iced::{Element, Font, Length, alignment};
use woop_term::{Block, BlockState};

use crate::{Message, completion, glyphs, ui, view};

/// Longest search text kept.
const MAX_QUERY_CHARS: usize = 100;

/// Commands shown at once; the list follows the chosen one.
const VISIBLE: usize = 12;

/// A command in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    id: u64,
    title: String,
    place: Option<String>,
    /// `None` while it runs, or if the shell reported none.
    exit_code: Option<i32>,
    running: bool,
    /// What is searched, in lower case.
    text: String,
    /// How it ended, as it is shown.
    result: String,
}

impl Item {
    fn failed(&self) -> bool {
        self.exit_code.is_some_and(|code| code != 0)
    }
}

/// A row as it is drawn: text that programs or the shell gave, within the
/// budget for symbols (ADR 0034).
#[derive(Debug, Clone)]
struct Row {
    index: usize,
    title: String,
    place: Option<String>,
}

/// What a key press in the list leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The list stays open.
    Stay,
    /// Close the list.
    Close,
    /// Close the list and go to this block.
    Go(u64),
}

/// The open list.
#[derive(Debug)]
pub struct BlockList {
    /// The pane whose commands these are.
    pub pane: u64,
    font: Font,
    /// Newest first.
    items: Vec<Item>,
    query: String,
    only_failed: bool,
    /// The items that match, by their place in `items`.
    found: Vec<usize>,
    failed: usize,
    selected: usize,
    rows: Vec<Row>,
}

/// Text that comes from the shell, without characters that make it read
/// differently from what it is.
fn clean(value: &str) -> String {
    let hidden = |ch: char| ch.is_control() || completion::is_deceptive(ch);
    value.chars().filter(|&ch| !hidden(ch)).collect()
}

impl BlockList {
    /// The list of `blocks`, of the pane `pane`.
    pub fn new(pane: u64, blocks: &[Block], font: Font) -> Self {
        let items = blocks
            .iter()
            .rev()
            .filter(|block| block.state() != BlockState::Prompt)
            .map(|block| Item {
                id: block.id(),
                title: clean(block.title()),
                text: String::new(),
                place: block.place().map(clean),
                exit_code: block.exit_code(),
                running: block.state() == BlockState::Running,
                result: view::result_label(block.state(), block.exit_code(), block.duration()),
            })
            .collect();
        Self::of(pane, items, font)
    }

    fn of(pane: u64, mut items: Vec<Item>, font: Font) -> Self {
        for item in &mut items {
            let place = item.place.as_deref().unwrap_or_default();
            item.text = format!("{} {place}", item.title).to_lowercase();
        }
        let failed = items.iter().filter(|item| item.failed()).count();
        let mut list = Self {
            pane,
            font,
            items,
            query: String::new(),
            only_failed: false,
            found: Vec::new(),
            failed,
            selected: 0,
            rows: Vec::new(),
        };
        list.find();
        list
    }

    /// Looks for the items that match what was typed: every word, whatever
    /// its case, in the command or its directory.
    fn find(&mut self) {
        let query = self.query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let matches = |item: &Item| {
            let words = words.iter().all(|word| item.text.contains(word));
            (!self.only_failed || item.failed()) && words
        };
        self.found = (0..self.items.len())
            .filter(|&index| matches(&self.items[index]))
            .collect();
        self.selected = 0;
        self.draw();
    }

    /// Prepares the rows in view.
    fn draw(&mut self) {
        let first = self.selected.saturating_sub(VISIBLE - 1);
        self.rows = self
            .found
            .iter()
            .skip(first)
            .take(VISIBLE)
            .map(|&index| {
                let item = &self.items[index];
                Row {
                    index,
                    title: glyphs::drawable_text(&item.title, self.font),
                    place: item
                        .place
                        .as_deref()
                        .map(|place| glyphs::drawable_name(place, ui::font())),
                }
            })
            .collect();
    }

    /// Shows only the commands that failed, or all of them.
    pub fn show_failed(&mut self, only: bool) {
        self.only_failed = only;
        self.find();
    }

    /// Handles a key press. `typed` is the text it wrote, if any.
    pub fn key(&mut self, key: &Key, modifiers: Modifiers, typed: Option<&str>) -> Outcome {
        let last = self.found.len().saturating_sub(1);
        let to = match key {
            Key::Named(Named::Escape) => return Outcome::Close,
            Key::Named(Named::Enter) => {
                return self
                    .found
                    .get(self.selected)
                    .map_or(Outcome::Stay, |&index| Outcome::Go(self.items[index].id));
            }
            Key::Named(Named::Tab) => {
                // With other keys it is a shortcut, such as the next session.
                if !modifiers.control() && !modifiers.alt() && !modifiers.logo() {
                    self.show_failed(!self.only_failed);
                }
                return Outcome::Stay;
            }
            Key::Named(Named::Backspace) => {
                self.query.pop();
                self.find();
                return Outcome::Stay;
            }
            Key::Named(Named::ArrowDown) if self.selected == last => Some(0),
            Key::Named(Named::ArrowDown) => Some(self.selected + 1),
            Key::Named(Named::ArrowUp) => Some(self.selected.checked_sub(1).unwrap_or(last)),
            Key::Named(Named::PageDown) => Some((self.selected + VISIBLE).min(last)),
            Key::Named(Named::PageUp) => Some(self.selected.saturating_sub(VISIBLE)),
            _ => None,
        };
        if let Some(to) = to {
            self.selected = to;
            self.draw();
            return Outcome::Stay;
        }
        // Shortcuts (Ctrl or Cmd with a key) are not text; AltGr, reported
        // as Ctrl+Alt, types characters.
        let shortcut = (modifiers.control() && !modifiers.alt()) || modifiers.logo();
        if !shortcut && let Some(typed) = typed {
            let typed: String = typed.chars().filter(|ch| !ch.is_control()).collect();
            let length = self.query.chars().count() + typed.chars().count();
            if !typed.is_empty() && length <= MAX_QUERY_CHARS {
                self.query.push_str(&typed);
                self.find();
            }
        }
        Outcome::Stay
    }

    /// The list, as a panel.
    pub fn view(&self, style: ui::Style) -> Element<'_, Message> {
        let query = if self.query.is_empty() {
            ui::label("Find a command", 15.0, style.muted)
        } else {
            ui::label(format!("{}\u{2502}", self.query), 15.0, style.text)
        };
        let filter = |name: &str, count: usize, only: bool| {
            button(ui::label(format!("{name} {count}"), ui::SMALL, style.text))
                .on_press(Message::BlocksFailed(only))
                .padding([4.0, 10.0])
                .style(ui::row_style(style, self.only_failed == only))
        };
        let head = row![
            ui::Icon::Search.view(16.0, style.muted),
            container(query).width(Length::Fill).clip(true),
            filter("All", self.items.len(), false),
            filter("Failed", self.failed, true),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center);
        let divider = || {
            container(iced::widget::Space::new())
                .width(Length::Fill)
                .height(1)
                .style(ui::fill(style.line))
        };
        let chosen = self.found.get(self.selected);
        let mut list = column![].spacing(1);
        if self.rows.is_empty() {
            let none = if self.items.is_empty() {
                "Nothing was run here yet"
            } else if self.only_failed && self.query.is_empty() {
                "No command failed"
            } else {
                "No command matches"
            };
            let none = ui::label(none, ui::TEXT, style.muted);
            list = list.push(container(none).padding([6.0, 10.0]));
        }
        let rows = self.rows.iter().map(|shown| {
            let item = &self.items[shown.index];
            let color = if item.failed() {
                style.failure
            } else if item.running {
                style.accent
            } else {
                style.line
            };
            let mark = container(iced::widget::Space::new())
                .width(3)
                .height(16)
                .style(ui::fill(color));
            let title = text(&shown.title)
                .font(self.font)
                .size(ui::TEXT)
                .color(style.text)
                .wrapping(text::Wrapping::None);
            let mut line = row![mark, container(title).width(Length::Fill).clip(true)]
                .spacing(10)
                .align_y(alignment::Vertical::Center);
            if let Some(place) = &shown.place {
                let place = ui::cut(place, 120.0);
                line = line.push(ui::label(place, ui::SMALL, style.muted));
            }
            let color = if item.failed() {
                style.failure
            } else {
                style.muted
            };
            line = line.push(ui::label(item.result.clone(), ui::SMALL, color));
            button(line)
                .on_press(Message::BlocksGo(item.id))
                .width(Length::Fill)
                .padding([6.0, 10.0])
                .style(ui::row_style(style, chosen == Some(&shown.index)))
                .into()
        });
        let list = container(list.extend(rows)).padding(6);
        let hint = ui::label(
            "Enter goes to the command \u{b7} Tab shows only what failed",
            ui::SMALL,
            style.muted,
        );
        container(column![
            container(head).padding([10.0, 16.0]),
            divider(),
            list,
            divider(),
            container(hint).padding([8.0, 16.0]),
        ])
        .max_width(720.0)
        .clip(true)
        .style(ui::surface(style.card, style.line, ui::PANEL_RADIUS))
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(commands: &[(&str, &str, Option<i32>)]) -> BlockList {
        let items = commands
            .iter()
            .zip(1..)
            .map(|(&(title, place, exit_code), id)| Item {
                id,
                title: title.to_owned(),
                text: String::new(),
                place: Some(place.to_owned()),
                exit_code,
                running: exit_code.is_none(),
                result: String::new(),
            })
            .collect();
        BlockList::of(0, items, Font::MONOSPACE)
    }

    fn some() -> BlockList {
        list(&[
            ("npm run dev", "web", None),
            ("cargo test", "woop", Some(101)),
            ("git status", "woop", Some(0)),
            ("nosuch", "web", Some(1)),
        ])
    }

    fn press(list: &mut BlockList, key: Named) -> Outcome {
        list.key(&Key::Named(key), Modifiers::empty(), None)
    }

    fn write(list: &mut BlockList, text: &str) {
        for ch in text.chars() {
            let typed = ch.to_string();
            let key = Key::Character(typed.as_str().into());
            assert_eq!(
                list.key(&key, Modifiers::empty(), Some(&typed)),
                Outcome::Stay
            );
        }
    }

    fn ids(list: &BlockList) -> Vec<u64> {
        list.found
            .iter()
            .map(|&index| list.items[index].id)
            .collect()
    }

    #[test]
    fn finds_by_every_word_in_the_command_or_its_directory() {
        let mut list = some();
        assert_eq!(ids(&list), [1, 2, 3, 4]);
        write(&mut list, "WOOP t");
        assert_eq!(ids(&list), [2, 3]);
        write(&mut list, "est");
        assert_eq!(ids(&list), [2]);
        for _ in 0..8 {
            press(&mut list, Named::Backspace);
        }
        assert_eq!(ids(&list), [1, 2, 3, 4]);
    }

    #[test]
    fn tab_leaves_only_what_failed() {
        let mut list = some();
        assert_eq!(list.failed, 2);
        press(&mut list, Named::Tab);
        assert_eq!(ids(&list), [2, 4]);
        write(&mut list, "web");
        assert_eq!(ids(&list), [4]);
        assert_eq!(press(&mut list, Named::Enter), Outcome::Go(4));
        press(&mut list, Named::Tab);
        assert_eq!(ids(&list), [1, 4]);
        // Ctrl+Tab is a shortcut of the window.
        list.key(&Key::Named(Named::Tab), Modifiers::CTRL, None);
        assert_eq!(ids(&list), [1, 4]);
    }

    #[test]
    fn the_choice_stays_within_the_list() {
        let mut list = some();
        press(&mut list, Named::ArrowUp);
        assert_eq!(press(&mut list, Named::Enter), Outcome::Go(4));
        press(&mut list, Named::ArrowDown);
        assert_eq!(press(&mut list, Named::Enter), Outcome::Go(1));
        press(&mut list, Named::PageDown);
        assert_eq!(press(&mut list, Named::Enter), Outcome::Go(4));
        press(&mut list, Named::PageUp);
        assert_eq!(press(&mut list, Named::Enter), Outcome::Go(1));
        assert_eq!(press(&mut list, Named::Escape), Outcome::Close);
    }

    #[test]
    fn nothing_found_chooses_nothing() {
        let mut list = some();
        write(&mut list, "zzz");
        let keys = [
            Named::ArrowDown,
            Named::ArrowUp,
            Named::PageDown,
            Named::PageUp,
            Named::Enter,
        ];
        for key in keys {
            assert_eq!(press(&mut list, key), Outcome::Stay);
        }
        let mut empty = super::tests::list(&[]);
        for key in keys {
            assert_eq!(press(&mut empty, key), Outcome::Stay);
        }
    }

    #[test]
    fn what_is_chosen_is_always_in_view_and_few_rows_are_prepared() {
        let name = "x";
        let mut list = list(&vec![(name, name, Some(0)); 100]);
        for _ in 0..150 {
            press(&mut list, Named::ArrowDown);
            assert!(list.rows.len() <= VISIBLE);
            let chosen = list.found[list.selected];
            assert!(list.rows.iter().any(|row| row.index == chosen));
        }
    }

    #[test]
    fn shortcuts_are_not_text_and_the_text_is_bounded() {
        let mut list = some();
        let key = Key::Character("v".into());
        list.key(&key, Modifiers::CTRL, Some("v"));
        list.key(&key, Modifiers::LOGO, Some("v"));
        list.key(&key, Modifiers::empty(), Some("\u{1b}"));
        assert_eq!(list.query, "");
        write(&mut list, &"a".repeat(300));
        assert_eq!(list.query.chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn what_the_shell_gave_is_cleaned() {
        assert_eq!(clean("rm\u{202e} -rf\u{200b}\u{7} x"), "rm -rf x");
    }
}
