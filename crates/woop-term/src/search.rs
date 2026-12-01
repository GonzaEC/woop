//! Searching the text on the screen and in the scrollback (ADR 0037).

use std::collections::VecDeque;
use std::ops::Range;

use crate::screen::Screen;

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

    /// Where the screen shows the text, as rows with their columns. Text
    /// that goes on in the next row is one match, in several pieces, each
    /// with the number of its match. Hidden text is not shown, so not found.
    pub fn places(&self, screen: &Screen) -> Vec<(usize, usize, Range<usize>)> {
        let mut found = Vec::new();
        let mut number = 0;
        let mut matcher = Matcher::new(self);
        for row in 0..screen.rows {
            for (col, cell) in screen.row(row).iter().enumerate() {
                if cell.spacer {
                    continue;
                }
                let ch = if cell.style.hidden { ' ' } else { cell.ch };
                let width = if cell.wide { 2 } else { 1 };
                let Some((start, end)) = matcher.next((row, col), ch) else {
                    continue;
                };
                for piece in start.0..=end.0 {
                    let first = if piece == start.0 { start.1 } else { 0 };
                    let last = if piece == end.0 {
                        (end.1 + width).min(screen.cols)
                    } else {
                        screen.cols
                    };
                    found.push((number, piece, first..last));
                }
                number += 1;
            }
            if !screen.wrapped.get(row).copied().unwrap_or(false) {
                matcher.restart();
            }
        }
        found
    }

    /// Where a row of the screen holds the text, as columns.
    #[cfg(test)]
    fn columns(&self, row: &[crate::screen::Cell]) -> Vec<Range<usize>> {
        let screen = Screen::of_one_row(row);
        let places = self.places(&screen).into_iter();
        places.map(|(_, _, columns)| columns).collect()
    }
}

/// Looks for a text in characters given one by one, each read a bounded
/// number of times, and remembers as many places as the text has characters.
pub(crate) struct Matcher<'a, P> {
    query: &'a Query,
    matched: usize,
    places: VecDeque<P>,
}

impl<'a, P: Copy> Matcher<'a, P> {
    pub(crate) fn new(query: &'a Query) -> Self {
        Self {
            query,
            matched: 0,
            places: VecDeque::with_capacity(query.chars.len() + 1),
        }
    }

    /// What follows is not next to what came before.
    pub(crate) fn restart(&mut self) {
        self.matched = 0;
        self.places.clear();
    }

    /// The next character and its place. The places of the first and last
    /// characters of the text, if it ends here.
    pub(crate) fn next(&mut self, place: P, ch: char) -> Option<(P, P)> {
        let Query { chars, back } = self.query;
        self.places.push_back(place);
        if self.places.len() > chars.len() {
            self.places.pop_front();
        }
        let ch = fold(ch);
        while self.matched > 0 && ch != chars[self.matched] {
            self.matched = back[self.matched - 1];
        }
        if ch == chars[self.matched] {
            self.matched += 1;
        }
        if self.matched < chars.len() {
            return None;
        }
        let start = *self.places.front()?;
        // Without overlaps.
        self.restart();
        Some((start, place))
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
    fn text_that_goes_on_in_the_next_row_is_found() {
        let mut terminal = Terminal::new(TerminalSize::new(4, 8));
        terminal.advance("first needle\r\nnee\r\ndle".as_bytes());
        // `first ne` and `edle`: one match. `nee` and `dle` are two lines.
        let needle = query("needle");
        let places = needle.places(&terminal.screen());
        assert_eq!(places, [(0, 0, 6..8), (0, 1, 0..4)]);
        assert_eq!(terminal.find(&needle, -1), Found { index: 1, total: 1 });
        assert_eq!(terminal.selection_text().as_deref(), Some("needle"));
        // A row that is full, and another line after it.
        let mut full = Terminal::new(TerminalSize::new(4, 8));
        full.advance("12345nee\r\ndle".as_bytes());
        assert!(needle.places(&full.screen()).is_empty());
        assert_eq!(full.find(&needle, -1).total, 0);
        // Over several rows, and with a wide character at the edge.
        let mut terminal = Terminal::new(TerminalSize::new(6, 4));
        terminal.advance("abcdefghijk".as_bytes());
        let places = query("cdefghi").places(&terminal.screen());
        assert_eq!(places, [(0, 0, 2..4), (0, 1, 0..4), (0, 2, 0..1)]);
        let mut terminal = Terminal::new(TerminalSize::new(4, 4));
        terminal.advance("abc漢d".as_bytes());
        assert_eq!(
            query("c漢").places(&terminal.screen()),
            [(0, 0, 2..4), (0, 1, 0..2)]
        );
        assert_eq!(terminal.find(&query("c漢"), -1).total, 1);
        assert_eq!(terminal.selection_text().as_deref(), Some("c漢"));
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
            let mut matcher = Matcher::new(&query);
            for &(col, ch) in &row {
                assert!(matcher.next(col, ch).is_none());
            }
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
