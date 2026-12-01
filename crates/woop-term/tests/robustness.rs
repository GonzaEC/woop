//! Property-based robustness tests: program output is untrusted, so the
//! terminal must behave for *any* input, not only for the cases written by
//! hand (ADR 0012).
//!
//! Inputs are built from tokens that matter to the parser and the mark
//! scanner (escape sequences, marks, clears, control characters, high
//! bytes), mixed with plain text, so random cases reach deep states quickly.
//! When a property fails, proptest shrinks the input to a minimal example.

use proptest::prelude::*;
use woop_term::{
    BlockRows, BlockState, SelectionKind, SelectionPoint, Terminal, TerminalMode, TerminalSize,
    input, shell_integration::MarkToken,
};

/// Pieces of output that exercise the parser and the mark scanner, including
/// arbitrary bytes, so most inputs are invalid or split UTF-8.
fn token() -> impl Strategy<Value = Vec<u8>> {
    let fixed: Vec<&'static [u8]> = vec![
        b"\x1b]133;A\x07",
        b"\x1b]133;B\x07",
        b"\x1b]133;C\x07",
        b"\x1b]133;D;0\x07",
        b"\x1b]133;D;1\x1b\\",
        b"\x1b]0;title\x07",
        b"\x1b]9;notice\x07",
        b"\x1b]9;a\x01\x7fb\x07",
        b"\x1b]777;notify;title;body\x1b\\",
        b"\x1b]9;4;3;0\x07",
        b"\x1b]9;",
        b"\x1b]",
        b"\x1b[",
        b"\x1b",
        b"\x1bc",
        b"\x1b[3J",
        b"\x1b[2J",
        b"\x1b[H",
        b"\x1b[?1049h",
        b"\x1b[?1049l",
        b"\x1b[?2026h",
        b"\x1b[?2026l",
        b"\x1b[5S",
        b"\x1b[3T",
        b"\x1b[2;4r",
        b"\x1b[1;31m",
        b"\x1b[0m",
        b"\x1b[6n",
        b"\x1bP",
        b"\x1b_",
        b"\r\n",
        b"\r",
        b"\n",
        b"\x07",
        b"\x18",
        b"\x1a",
        b"\x7f",
        b"\x08",
        b"\t",
        b"$ ",
        "日本".as_bytes(),
        "e\u{301}".as_bytes(),
    ];
    let symbols = prop::sample::select(vec![b';', b':', b'?', b'J', b'c', b'\\', b']', b'[']);
    // After ESC the parser ignores high bytes, so these pairs exercise the
    // scanner without producing invalid UTF-8 in text.
    let escaped_high =
        prop::sample::select(vec![0x7f_u8, 0x80, 0xc3, 0xff]).prop_map(|byte| vec![0x1b, byte]);
    let common = prop_oneof![
        4 => prop::sample::select(fixed).prop_map(<[u8]>::to_vec),
        3 => "[a-z ]{1,40}".prop_map(String::into_bytes),
        1 => (0u8..=9).prop_map(|digit| vec![b'0' + digit]),
        1 => symbols.prop_map(|byte| vec![byte]),
        1 => escaped_high,
        1 => prop::collection::vec(0u8..0x80, 1..8),
    ];
    prop_oneof![
        16 => common,
        2 => prop::collection::vec(any::<u8>(), 1..8),
        // Enough lines to fill and trim the scrollback within a few tokens.
        1 => Just("line\r\n".repeat(3_000).into_bytes()),
        // Lead bytes of multi-byte characters, often left incomplete.
        2 => prop::sample::select(vec![0x80_u8, 0xc3, 0xcc, 0xce, 0xe6, 0xf0, 0xff]).prop_map(|byte| vec![byte]),
    ]
}

/// Arbitrary output, including invalid and split UTF-8.
fn output(max_tokens: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(token(), 0..max_tokens).prop_map(|tokens| tokens.concat())
}

/// Something that can happen to a terminal.
#[derive(Debug, Clone)]
enum Op {
    Output(Vec<u8>),
    Resize(u16, u16),
    Scroll(i32),
    Select(SelectionKind, usize, usize, usize, usize),
    Collapse(usize),
}

fn op() -> impl Strategy<Value = Op> {
    let kind = prop::sample::select(vec![
        SelectionKind::Simple,
        SelectionKind::Word,
        SelectionKind::Line,
        SelectionKind::Block,
    ]);
    prop_oneof![
        6 => output(60).prop_map(Op::Output),
        1 => (1u16..40, 1u16..120).prop_map(|(rows, cols)| Op::Resize(rows, cols)),
        1 => (-50i32..50).prop_map(Op::Scroll),
        1 => (0usize..8).prop_map(Op::Collapse),
        1 => (kind, 0usize..60, 0usize..200, 0usize..60, 0usize..200)
            .prop_map(|(kind, r1, c1, r2, c2)| Op::Select(kind, r1, c1, r2, c2)),
    ]
}

/// A block's rows relative to the top of the screen (negative in the
/// scrollback).
type RelativeRows = (i64, Option<i64>, Option<i64>);

/// Everything observable about a terminal that must not depend on how its
/// output was split into reads. The scrollback's exact length does: it is
/// trimmed back to 10,000 lines once it passes 10,400, and when that happens
/// depends on read boundaries. Blocks are therefore compared by position
/// relative to the screen, within the history both terminals still keep.
#[derive(Debug, PartialEq)]
struct Observed {
    screen: woop_term::Screen,
    blocks: Vec<(String, Option<i32>, BlockState, Option<RelativeRows>)>,
}

/// The screen without what legitimately differs: block durations depend on
/// the clock, and block indexes on how many old blocks were trimmed.
fn comparable_screen(term: &Terminal) -> woop_term::Screen {
    let mut screen = term.screen();
    for block in &mut screen.blocks {
        block.duration = None;
        block.id = 0;
    }
    if screen.awaiting_command.is_some() {
        screen.awaiting_command = Some(0);
    }
    if screen.command_prompt.is_some() {
        screen.command_prompt = Some(0);
    }
    screen
}

fn observe(term: &Terminal, kept_history: usize) -> Observed {
    let history = term.history_size() as i64;
    let relative = |rows: BlockRows| -> RelativeRows {
        let row = |row: usize| row as i64 - history;
        (row(rows.prompt), rows.output.map(row), rows.end.map(row))
    };
    Observed {
        screen: comparable_screen(term),
        blocks: term
            .blocks()
            .iter()
            .map(|block| {
                (
                    term.block_command(block.id()).unwrap_or_default(),
                    block.exit_code(),
                    block.state(),
                    term.block_rows(block).map(relative),
                )
            })
            .filter(|(.., rows)| rows.is_some_and(|rows| rows.0 >= -(kept_history as i64)))
            .collect(),
    }
}

/// Checks invariants that must hold after any input.
fn check_invariants(term: &Terminal) {
    let screen = term.screen();
    let size = term.size();
    assert_eq!(screen.rows, usize::from(size.rows));
    assert_eq!(screen.cols, usize::from(size.cols));
    assert_eq!(screen.cells.len(), screen.rows * screen.cols);
    if let Some(cursor) = screen.cursor {
        assert!(cursor.row < screen.rows && cursor.col < screen.cols);
    }
    let total_rows = term.history_size() + usize::from(size.rows);
    for block in term.blocks() {
        if let Some(rows) = term.block_rows(block) {
            assert!(rows.prompt < total_rows);
            for later in [rows.output, rows.end].into_iter().flatten() {
                assert!(later >= rows.prompt, "{rows:?}");
                assert!(later < total_rows);
            }
            if let (Some(output), Some(end)) = (rows.output, rows.end) {
                assert!(end >= output, "{rows:?}");
            }
        }
    }
    let _ = term.selection_text();

    // Blocks in view are in order, inside the screen and point at real blocks.
    let mut previous_start = 0;
    for block in &screen.blocks {
        assert!(term.blocks().iter().any(|real| real.id() == block.id));
        assert!(
            block.rows.start < block.rows.end && block.rows.end <= screen.rows,
            "{block:?}"
        );
        assert!(block.rows.start >= previous_start, "{:?}", screen.blocks);
        if let Some(row) = block.prompt_row {
            assert_eq!(row, block.rows.start);
        }
        previous_start = block.rows.start;
    }
}

proptest! {
    // 256 cases per property by default; set PROPTEST_CASES to search
    // longer, for example `PROPTEST_CASES=20000 cargo test --release`.
    #![proptest_config(ProptestConfig::default())]

    /// No sequence of output, resizes, scrolling and selection panics or
    /// breaks the terminal's invariants.
    #[test]
    fn any_input_keeps_the_terminal_consistent(
        rows in 1u16..30,
        cols in 1u16..100,
        ops in prop::collection::vec(op(), 1..20),
    ) {
        let mut term = Terminal::new(TerminalSize::new(rows, cols));
        for op in ops {
            match op {
                Op::Output(bytes) => term.advance(&bytes),
                Op::Resize(rows, cols) => term.resize(TerminalSize::new(rows, cols)),
                Op::Scroll(lines) => term.scroll(lines),
                Op::Collapse(index) => {
                    if let Some(id) = term.blocks().get(index).map(|block| block.id()) {
                        let _ = term.toggle_collapsed(id);
                    }
                }
                Op::Select(kind, r1, c1, r2, c2) => {
                    term.start_selection(kind, half(r1, c1));
                    term.extend_selection(half(r2, c2));
                }
            }
            check_invariants(&term);
            let _ = term.take_events();
        }
    }

    /// Searching any output finds only what is there, selects it in view
    /// and never panics.
    #[test]
    fn searching_any_output_selects_what_it_found(
        rows in 1u16..20,
        cols in 1u16..60,
        ops in prop::collection::vec(op(), 1..8),
        query in "[a-e ñ漢;]{1,4}",
        directions in prop::collection::vec(prop::sample::select(vec![-1, 1]), 1..6),
    ) {
        let mut term = Terminal::new(TerminalSize::new(rows, cols));
        for op in ops {
            match op {
                Op::Output(bytes) => term.advance(&bytes),
                Op::Resize(rows, cols) => term.resize(TerminalSize::new(rows, cols)),
                Op::Scroll(lines) => term.scroll(lines),
                Op::Collapse(index) => {
                    if let Some(id) = term.blocks().get(index).map(|block| block.id()) {
                        let _ = term.toggle_collapsed(id);
                    }
                }
                Op::Select(kind, r1, c1, r2, c2) => {
                    term.start_selection(kind, half(r1, c1));
                    term.extend_selection(half(r2, c2));
                }
            }
        }
        let query = woop_term::Query::new(&query).expect("a query");
        let mut total = None;
        for direction in directions {
            let found = term.find(&query, direction);
            prop_assert_eq!(*total.get_or_insert(found.total), found.total);
            prop_assert!(found.index <= found.total);
            prop_assert_eq!(found.index == 0, found.total == 0);
            check_invariants(&term);
            if found.total > 0 {
                // The match is in view, marked and selected.
                let screen = term.screen();
                let shown = screen.cells.iter().any(|cell| cell.selected);
                // Every piece marked is inside the screen.
                for (_, row, columns) in query.places(&screen) {
                    prop_assert!(row < screen.rows && columns.start < columns.end);
                    prop_assert!(columns.end <= screen.cols);
                }
                prop_assert!(shown, "{found:?}");
            }
        }
    }

    /// How output is split into reads never changes the result: the mark
    /// scanner and the emulator stay in step across read boundaries.
    #[test]
    fn splitting_output_into_reads_changes_nothing(
        bytes in output(200),
        cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..12),
    ) {
        let size = TerminalSize::new(8, 30);
        let mut whole = Terminal::new(size);
        whole.advance(&bytes);

        let mut split = Terminal::new(size);
        let mut points: Vec<usize> = cuts.iter().map(|cut| cut.index(bytes.len() + 1)).collect();
        points.sort_unstable();
        let mut start = 0;
        for point in points {
            split.advance(&bytes[start..point]);
            start = point;
        }
        split.advance(&bytes[start..]);

        let kept = whole.history_size().min(split.history_size());
        prop_assert_eq!(observe(&whole, kept), observe(&split, kept));
    }

    /// Whatever state garbage leaves behind, a full reset brings the
    /// terminal back: nothing (an open sequence, a synchronized update, the
    /// alternate screen) can keep later output from being shown.
    #[test]
    fn the_terminal_always_recovers(garbage in output(200)) {
        let mut term = Terminal::new(TerminalSize::new(6, 30));
        term.advance(&garbage);
        term.advance(b"\x18\x1bc");
        term.advance(b"recovered");

        prop_assert!(term.screen_text().contains("recovered"), "{:?}", term.screen_text());
    }

    /// Anyone can print a notice: whatever the output, its text has no
    /// control characters, is bounded, is taken once, and does not depend
    /// on how the output was split into reads.
    #[test]
    fn notices_are_clean_bounded_and_independent_of_reads(
        bytes in output(120),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut whole = Terminal::new(TerminalSize::new(10, 40));
        whole.advance(&bytes);
        let notice = whole.take_notice();
        prop_assert_eq!(whole.take_notice(), None);
        if let Some(notice) = &notice {
            prop_assert!(!notice.chars().any(char::is_control));
            prop_assert!(notice.chars().count() <= 256);
        }
        let (first, second) = bytes.split_at(cut.index(bytes.len() + 1));
        let mut split = Terminal::new(TerminalSize::new(10, 40));
        split.advance(first);
        split.advance(second);
        prop_assert_eq!(split.take_notice(), notice);
    }

    /// With a session token required, output that does not know it can
    /// never create a block or a prompt for the command editor, whatever
    /// marks and token guesses it contains (ADR 0018), nor choose the
    /// directory new panes open in (ADR 0022).
    #[test]
    fn output_cannot_forge_signed_marks(
        pieces in prop::collection::vec(
            prop_oneof![
                token(),
                Just(b"\x1b]133;A;woop=00000000000000000000000000000000\x07".to_vec()),
                Just(b"\x1b]133;A;cwd=/tmp\x07".to_vec()),
                Just(b"\x1b]133;A;woop=0;cwd=C:%5Cevil\x07".to_vec()),
                Just(b"\x1b]133;B;woop=\x07".to_vec()),
                Just(b"\x1b]133;D;0;woop=0\x1b\\".to_vec()),
                Just(b"$ ".to_vec()),
            ],
            0..60,
        )
    ) {
        let mut term = Terminal::new(TerminalSize::new(6, 30));
        term.require_mark_token(&MarkToken::generate());
        for piece in &pieces {
            term.advance(piece);
        }
        prop_assert!(term.blocks().is_empty());
        prop_assert_eq!(term.screen().command_prompt, None);
        prop_assert_eq!(term.awaiting_command(), None);
        prop_assert_eq!(term.current_directory(), None);
    }
}

/// Pasted text, biased towards control characters and line endings.
fn pasted() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            3 => "[a-z ]{1,10}",
            1 => prop::sample::select(vec!["\n", "\r\n", "\r", "\t", "\x1b", "\x1b[201~", "\x03", "\x7f", "\u{9b}", "\u{85}"])
                .prop_map(str::to_owned),
            1 => any::<char>().prop_map(String::from),
        ],
        0..30,
    )
    .prop_map(|parts| parts.concat())
}

fn modes() -> impl Strategy<Value = TerminalMode> {
    (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(app_cursor, bracketed_paste, alt_screen)| TerminalMode {
            app_cursor,
            bracketed_paste,
            alt_screen,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::default())]

    /// Pasted text is typed as text: it can never end a bracketed paste
    /// early or reach the shell as control keys.
    #[test]
    fn pasted_text_cannot_act_as_keys(text in pasted(), mode in modes()) {
        let bytes = input::encode_paste(&text, mode);
        let body = if mode.bracketed_paste {
            prop_assert!(bytes.starts_with(b"\x1b[200~"));
            prop_assert!(bytes.ends_with(b"\x1b[201~"));
            &bytes[6..bytes.len() - 6]
        } else {
            &bytes[..]
        };
        let body = std::str::from_utf8(body).expect("pasted text stays UTF-8");
        for ch in body.chars() {
            let allowed = !ch.is_control() || ch == '\t' || ch == '\r' || (mode.bracketed_paste && ch == '\n');
            prop_assert!(allowed, "{ch:?} in {body:?}");
        }
    }

    /// What may be pasted without asking reaches the application without a
    /// carriage return, or marked as a paste.
    #[test]
    fn what_is_not_asked_about_runs_nothing(text in pasted(), mode in modes()) {
        if !input::runs_when_pasted(&text, mode) {
            let bytes = input::encode_paste(&text, mode);
            prop_assert!(mode.bracketed_paste || !bytes.contains(&b'\r') && !bytes.contains(&b'\n'));
        }
    }

    /// A mark is not given to the emulator, which would do nothing with it:
    /// one that is cut in two is, and the screen is the same.
    #[test]
    fn marks_that_are_left_out_change_nothing(
        before in output(60),
        after in output(60),
        mark in prop::sample::select(vec![
            "\x1b\r]133;A\x07", "\x1b\x0b]133;A\x07", "\x1b\x1b]133;A\x07",
            "\x1b]133;A\x07", "\x1b]133;B\x1b\\", "\x1b]133;C;x=\u{f1}\x07", "\x1b]133;D;1\x1b\\",
        ]),
        cut in any::<prop::sample::Index>(),
    ) {
        let size = TerminalSize::new(6, 20);
        let bytes = [&before[..], mark.as_bytes(), &after[..]].concat();
        let mut whole = Terminal::new(size);
        whole.advance(&bytes);
        let mut cut_in_two = Terminal::new(size);
        // Inside the mark, so that neither part holds all of it.
        let at = before.len() + 1 + cut.index(mark.len() - 1);
        cut_in_two.advance(&bytes[..at]);
        cut_in_two.advance(&bytes[at..]);
        prop_assert_eq!(whole.screen_text(), cut_in_two.screen_text());
        prop_assert_eq!(whole.mode(), cut_in_two.mode());
        let cursor = |terminal: &Terminal| terminal.screen().cursor;
        prop_assert_eq!(cursor(&whole), cursor(&cut_in_two));
        prop_assert_eq!(whole.blocks().len(), cut_in_two.blocks().len());
    }

    /// A command from the editor is its pasted text plus one carriage
    /// return, and text typed into the shell's line never contains a line
    /// break that would run it early.
    #[test]
    fn editor_text_cannot_act_as_keys(text in pasted(), mode in modes()) {
        let command = input::encode_command(&text, mode);
        prop_assert_eq!(command.last(), Some(&b'\r'));
        let body = &command[..command.len() - 1];
        if !body.is_empty() {
            // A tab would ask the shell to complete, whatever the mode says.
            prop_assert_eq!(body, &input::encode_paste(&text.replace('\t', "    "), mode)[..]);
            prop_assert!(!body.contains(&b'\t'));
        }
        if let Some(line) = input::encode_text_for_line(&text, mode) {
            prop_assert!(!line.contains(&b'\r') && !line.contains(&b'\n'));
        }
    }

    /// Every key, with every combination of modifiers and modes, encodes
    /// without panicking.
    #[test]
    fn every_key_encodes(
        key in prop_oneof![
            prop::sample::select(vec![
                input::Key::Enter, input::Key::Backspace, input::Key::Tab, input::Key::Escape,
                input::Key::Up, input::Key::Down, input::Key::Left, input::Key::Right,
                input::Key::Home, input::Key::End, input::Key::PageUp, input::Key::PageDown,
                input::Key::Insert, input::Key::Delete,
            ]),
            any::<u8>().prop_map(input::Key::F),
            any::<char>().prop_map(input::Key::Char),
        ],
        shift in any::<bool>(),
        ctrl in any::<bool>(),
        alt in any::<bool>(),
        mode in modes(),
    ) {
        let modifiers = input::Modifiers { shift, ctrl, alt };
        if let Some(bytes) = input::encode_key(key, modifiers, mode) {
            prop_assert!(!bytes.is_empty());
        }
    }
}

/// A point on either half of a cell.
fn half(row: usize, col: usize) -> SelectionPoint {
    SelectionPoint {
        row,
        col,
        right_half: (row + col) % 2 == 1,
    }
}
