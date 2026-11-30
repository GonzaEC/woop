//! Searching the text on the screen and in the scrollback (ADR 0037).

use std::ops::Range;

use crate::screen::Cell;

/// Longest text searched for, in characters.
pub const MAX_QUERY_CHARS: usize = 200;

/// Text to look for, whatever its case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query(Vec<char>);

impl Query {
    /// A search for `text`, or `None` if there is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        let chars: Vec<char> = text.chars().take(MAX_QUERY_CHARS).map(fold).collect();
        (!chars.is_empty()).then_some(Self(chars))
    }

    /// Where a row of the screen holds the text, as columns, from left to
    /// right and without overlaps.
    pub fn columns(&self, row: &[Cell]) -> Vec<Range<usize>> {
        let mut text = Vec::with_capacity(row.len());
        let drawn = row.iter().enumerate().filter(|(_, cell)| !cell.spacer);
        text.extend(drawn.map(|(col, cell)| (col, cell.ch)));
        let mut found = Vec::new();
        self.find(&mut text, row.len(), &mut found);
        found
    }

    /// Adds to `found` where `text`, characters with their columns, holds
    /// the text searched for. `text` is folded in place.
    pub(crate) fn find(
        &self,
        text: &mut [(usize, char)],
        width: usize,
        found: &mut Vec<Range<usize>>,
    ) {
        for (_, ch) in text.iter_mut() {
            *ch = fold(*ch);
        }
        let mut at = 0;
        while at + self.0.len() <= text.len() {
            let end = at + self.0.len();
            let same = text[at..end].iter().map(|(_, ch)| ch).eq(&self.0);
            if same {
                // Up to the next character, to cover a wide one whole.
                let next = text.get(end).map_or(width, |(col, _)| *col);
                let last = text[end - 1].0;
                found.push(text[at].0..next.clamp(last + 1, last + 2));
                at = end;
            } else {
                at += 1;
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
}
