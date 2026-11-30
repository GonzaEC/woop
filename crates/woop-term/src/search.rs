//! Searching the text on the screen and in the scrollback (ADR 0037).

use std::ops::Range;

use crate::screen::Cell;

/// Longest text searched for, in characters.
pub const MAX_QUERY_CHARS: usize = 200;

/// Text to look for, whatever its case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    chars: Vec<char>,
    /// For each prefix, the length of its longest proper prefix that also
    /// ends it, so that a row is read once whatever it holds.
    back: Vec<usize>,
}

impl Query {
    /// A search for `text`, or `None` if there is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        let chars: Vec<char> = text.chars().take(MAX_QUERY_CHARS).map(fold).collect();
        if chars.is_empty() {
            return None;
        }
        let mut back = vec![0; chars.len()];
        let mut length = 0;
        for index in 1..chars.len() {
            while length > 0 && chars[index] != chars[length] {
                length = back[length - 1];
            }
            if chars[index] == chars[length] {
                length += 1;
            }
            back[index] = length;
        }
        Some(Self { chars, back })
    }

    /// Where a row of the screen holds the text, as columns, from left to
    /// right and without overlaps. Hidden text is not shown, so not found.
    pub fn columns(&self, row: &[Cell]) -> Vec<Range<usize>> {
        let drawn = row.iter().enumerate().filter(|(_, cell)| !cell.spacer);
        let char_of = |cell: &Cell| if cell.style.hidden { ' ' } else { cell.ch };
        let text: Vec<_> = drawn.map(|(col, cell)| (col, char_of(cell))).collect();
        let mut found = Vec::new();
        self.find(&text, row.len(), |columns| found.push(columns));
        found
    }

    /// Calls `found` with where `text`, characters with their columns, holds
    /// the text searched for. Reads each character a bounded number of
    /// times.
    pub(crate) fn find(
        &self,
        text: &[(usize, char)],
        width: usize,
        mut found: impl FnMut(Range<usize>),
    ) {
        let mut matched = 0;
        for (index, &(col, ch)) in text.iter().enumerate() {
            let ch = fold(ch);
            while matched > 0 && ch != self.chars[matched] {
                matched = self.back[matched - 1];
            }
            if ch == self.chars[matched] {
                matched += 1;
            }
            if matched == self.chars.len() {
                let start = text[index + 1 - matched].0;
                // Up to the next character, to cover a wide one whole.
                let next = text.get(index + 1).map_or(width, |(col, _)| *col);
                found(start..next.clamp(col + 1, col + 2));
                matched = 0;
            }
        }
    }
}

/// A character without its case. Those whose other case is several
/// characters stay as they are, so columns still match.
fn fold(ch: char) -> char {
    if ch.is_ascii() {
        return ch.to_ascii_lowercase();
    }
    let mut lower = ch.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) => lower,
        _ => ch,
    }
}

/// The result of going to a match.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    /// Which match is shown, from 1; 0 if there is none.
    pub index: usize,
    /// How many there are.
    pub total: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Terminal, TerminalSize};

    fn terminal(text: &str) -> Terminal {
        let mut terminal = Terminal::new(TerminalSize::new(4, 20));
        terminal.advance(text.as_bytes());
        terminal
    }

    fn query(text: &str) -> Query {
        Query::new(text).expect("a query")
    }

    #[test]
    fn rows_are_searched_whatever_the_case() {
        let screen = terminal("Error: no ERROR É").screen();
        assert_eq!(query("error").columns(screen.row(0)), [0..5, 10..15]);
        assert_eq!(
            query("é").columns(screen.row(0)),
            vec![std::ops::Range { start: 16, end: 17 }]
        );
        assert!(query("zzz").columns(screen.row(0)).is_empty());
        assert_eq!(Query::new(""), None);
        // Without overlaps.
        let screen = terminal("aaaa").screen();
        assert_eq!(query("aa").columns(screen.row(0)), [0..2, 2..4]);
    }

    #[test]
    fn wide_characters_are_covered_whole() {
        let screen = terminal("a漢字b").screen();
        assert_eq!(
            query("漢字").columns(screen.row(0)),
            vec![std::ops::Range { start: 1, end: 5 }]
        );
        assert_eq!(
            query("b").columns(screen.row(0)),
            vec![std::ops::Range { start: 5, end: 6 }]
        );
    }

    #[test]
    fn going_through_the_matches_selects_and_shows_them() {
        let text: String = (0..50).map(|line| format!("line {line}\r\n")).collect();
        let mut terminal = terminal(&text);
        let line = query("LINE 1");
        // Lines 1 and 10 to 19. The newest comes first.
        assert_eq!(
            terminal.find(&line, -1),
            Found {
                index: 11,
                total: 11
            }
        );
        assert_eq!(terminal.selection_text().as_deref(), Some("line 1"));
        assert!(terminal.screen_text_shown().contains("line 19"));
        assert_eq!(terminal.find(&line, -1).index, 10);
        assert!(terminal.screen_text_shown().contains("line 18"));
        assert_eq!(terminal.find(&line, 1).index, 11);
        // Around the ends.
        assert_eq!(terminal.find(&line, 1).index, 1);
        assert_eq!(terminal.find(&line, -1).index, 11);
        assert_eq!(terminal.find(&query("nothing"), -1), Found::default());
        assert!(!terminal.has_selection());
    }

    #[test]
    fn a_match_hidden_in_a_collapsed_block_is_shown() {
        let mut terminal = Terminal::new(TerminalSize::new(6, 40));
        let output = "one\r\nneedle\r\nthree\r\nfour\r\n";
        let run =
            format!("\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07{output}\x1b]133;D;0\x07");
        terminal.advance(run.as_bytes());
        terminal.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        let id = terminal.blocks()[0].id();
        assert_eq!(terminal.toggle_collapsed(id), Some(true));
        assert!(!terminal.screen_text_shown().contains("needle"));
        assert_eq!(terminal.find(&query("needle"), -1).total, 1);
        assert!(!terminal.blocks()[0].is_collapsed());
        assert!(terminal.screen_text_shown().contains("needle"));
    }

    #[test]
    fn jumping_to_failed_commands_skips_the_others() {
        let mut terminal = Terminal::new(TerminalSize::new(3, 40));
        for (name, code) in [
            ("bad", 1),
            ("good", 0),
            ("good", 0),
            ("worse", 2),
            ("good", 0),
        ] {
            let run = format!(
                "\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n\x1b]133;C\x07x\r\ny\r\n\x1b]133;D;{code}\x07"
            );
            terminal.advance(run.as_bytes());
        }
        terminal.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        assert!(terminal.jump_to_failed(-1));
        assert!(terminal.screen_text_shown().contains("worse"));
        assert!(terminal.jump_to_failed(-1));
        assert!(terminal.screen_text_shown().contains("bad"));
        assert!(!terminal.jump_to_failed(-1));
        assert!(terminal.jump_to_failed(1));
        assert!(terminal.screen_text_shown().contains("worse"));
    }

    #[test]
    fn a_crafted_row_is_searched_in_one_pass() {
        // Each place almost matches: comparing at each of them would read
        // the row two hundred times over.
        let row: Vec<_> = (0..60_000).map(|col| (col, 'a')).collect();
        let query = query(&("a".repeat(199) + "b"));
        let start = std::time::Instant::now();
        for _ in 0..20 {
            query.find(&row, row.len(), |_| panic!("found"));
        }
        // About 10 ms in a debug build, against seconds.
        assert!(start.elapsed().as_millis() < 1_500, "{:?}", start.elapsed());
    }

    #[test]
    fn hidden_text_is_not_found() {
        let mut terminal = terminal("a\x1b[8msecret\x1b[0mb");
        assert!(query("secret").columns(terminal.screen().row(0)).is_empty());
        assert_eq!(terminal.find(&query("secret"), -1), Found::default());
    }

    #[test]
    fn a_partial_match_does_not_hide_the_one_inside_it() {
        let screen = terminal("ababac aabaab").screen();
        assert_eq!(query("abac").columns(screen.row(0)).len(), 1);
        assert_eq!(query("aab").columns(screen.row(0)), [7..10, 10..13]);
    }

    #[test]
    fn a_jump_shows_the_prompt_also_above_a_fold() {
        let mut terminal = Terminal::new(TerminalSize::new(8, 40));
        for name in ["one", "two", "three"] {
            let output = "line\r\n".repeat(9);
            let run = format!(
                "\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n\x1b]133;C\x07{output}\x1b]133;D;0\x07"
            );
            terminal.advance(run.as_bytes());
        }
        terminal.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        let third = terminal.blocks()[2].id();
        assert_eq!(terminal.toggle_collapsed(third), Some(true));
        assert!(!terminal.screen_text_shown().contains("$ two"));
        assert!(terminal.jump_to_block(-1));
        assert!(terminal.screen_text_shown().contains("$ two"));
    }

    #[test]
    fn only_what_is_selected_is_copied_next_to_a_wide_character_that_did_not_fit() {
        use crate::{SelectionKind, SelectionPoint};
        let copy = |text: &str, row: usize| {
            let mut terminal = Terminal::new(TerminalSize::new(4, 3));
            terminal.advance(text.as_bytes());
            terminal.start_selection(SelectionKind::Simple, SelectionPoint::new(row, 0));
            terminal.extend_selection(SelectionPoint {
                row,
                col: 2,
                right_half: true,
            });
            terminal.selection_text().unwrap_or_default()
        };
        // It copied the X of the row above, and in the top row it read
        // outside the grid.
        assert!(!copy("Xyz\r\nab漢", 1).contains('X'));
        assert!(copy("ab漢", 0).starts_with("ab"));
        assert_eq!(copy("a漢b", 0).trim_end(), "a漢");
    }

    #[test]
    fn a_block_selection_past_the_last_column_is_copied_without_a_panic() {
        use crate::{SelectionKind, SelectionPoint};
        for (from, to) in [(true, false), (false, true), (true, true), (false, false)] {
            let mut terminal = Terminal::new(TerminalSize::new(4, 10));
            terminal.advance(b"0123456789\r\n0123456789");
            let point = |row, right_half| SelectionPoint {
                row,
                col: 9,
                right_half,
            };
            terminal.start_selection(SelectionKind::Block, point(0, from));
            terminal.extend_selection(point(1, to));
            let _ = terminal.selection_text();
        }
    }

    #[test]
    fn dragging_past_the_text_copies_no_line_break() {
        use crate::{SelectionKind, SelectionPoint};
        let mut terminal = Terminal::new(TerminalSize::new(4, 10));
        terminal.advance(b"xy\r\nab");
        let copy = |terminal: &mut Terminal, kind, row| {
            terminal.start_selection(kind, SelectionPoint::new(0, 0));
            terminal.extend_selection(SelectionPoint {
                row,
                col: 5,
                right_half: true,
            });
            terminal.selection_text().unwrap_or_default()
        };
        let simple = SelectionKind::Simple;
        assert_eq!(copy(&mut terminal, simple, 1), "xy\nab");
        assert_eq!(copy(&mut terminal, simple, 2), "xy\nab");
        terminal.advance(b"\x1b[2J\x1b[Hxy");
        assert_eq!(copy(&mut terminal, simple, 1), "xy");
    }
}
