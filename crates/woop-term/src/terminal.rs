//! Terminal state: escape sequence parsing and the screen grid.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, TermMode};
use alacritty_terminal::vte::ansi::{Handler, NamedPrivateMode, Processor, Timeout};

use crate::blocks::{self, Block, BlockList, BlockRows, ViewLine};
use crate::guard::{Guard, MAX_RUN};
use crate::marks::{Found as FoundMark, Mark, MarkScanner};
use crate::screen::{Cell, Screen};
use crate::search::{Found, Matcher, Query};
use crate::selection::{SelectionKind, SelectionPoint};
use crate::shell_integration::MarkToken;

/// Size of the terminal screen, in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    /// Number of visible rows.
    pub rows: u16,
    /// Number of visible columns.
    pub cols: u16,
}

/// Fewest columns a terminal can have: a wide character takes two, and the
/// emulator cannot place one in a narrower grid.
pub const MIN_COLUMNS: u16 = 2;

impl TerminalSize {
    /// Creates a size of `rows` by `cols` cells.
    ///
    /// Sizes are clamped to at least one row and [`MIN_COLUMNS`] columns.
    pub fn new(rows: u16, cols: u16) -> Self {
        Self {
            rows: rows.max(1),
            cols: cols.max(MIN_COLUMNS),
        }
    }

    /// Returns this size clamped like [`TerminalSize::new`], for sizes
    /// built directly from their fields.
    fn clamped(self) -> Self {
        Self::new(self.rows, self.cols)
    }
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

impl From<TerminalSize> for woop_pty::PtySize {
    fn from(size: TerminalSize) -> Self {
        Self::new(size.rows, size.cols)
    }
}

/// Position of the cursor on the visible screen, zero-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPosition {
    /// Row, counted from the top of the screen.
    pub row: usize,
    /// Column, counted from the left edge.
    pub col: usize,
}

/// Notifications produced while processing terminal output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    /// The application changed the window title.
    Title(String),
    /// The application reset the window title to its default.
    ResetTitle,
    /// The application rang the bell.
    Bell,
    /// Bytes that must be written back to the process, such as the answer
    /// to a cursor position query.
    Reply(String),
}

/// Forwards events from the emulator to the owning [`Terminal`].
#[derive(Clone)]
pub(crate) struct EventProxy {
    sender: Sender<TerminalEvent>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let event = match event {
            Event::Title(title) => TerminalEvent::Title(sanitize_title(&title)),
            Event::ResetTitle => TerminalEvent::ResetTitle,
            Event::Bell => TerminalEvent::Bell,
            Event::PtyWrite(text) => TerminalEvent::Reply(text),
            _ => return,
        };
        // The receiver lives as long as the terminal, so a failed send only
        // happens during teardown and can be ignored.
        let _ = self.sender.send(event);
    }
}

/// Removes control characters from a title set by a program and limits its
/// length: the title reaches the operating system's window decorations.
pub(crate) fn sanitize_title(title: &str) -> String {
    title
        .chars()
        .filter(|&ch| !ch.is_control() && !is_invisible_format(ch))
        .take(MAX_TITLE_CHARS)
        .collect()
}

/// Invisible formatting characters that can make a title read differently
/// from what it contains: bidirectional overrides and isolates, zero-width
/// characters and the byte order mark.
fn is_invisible_format(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}'
    )
}

/// Emulated terminal screen.
///
/// Feed process output with [`Terminal::advance`] and read the resulting
/// screen with [`Terminal::screen_lines`] or [`Terminal::screen_text`].
pub struct Terminal {
    term: Term<EventProxy>,
    parser: Processor,
    events: Receiver<TerminalEvent>,
    size: TerminalSize,
    marks: MarkScanner,
    blocks: BlockList,
    /// History size after the last update, to notice when it is cleared.
    history: usize,
    /// The window was resized while the alternate screen was shown, so the
    /// hidden scrollback was reflowed and must be recounted.
    reflowed_unseen: bool,
    /// The start of a character cut off at the end of the last output,
    /// waiting for the rest of it.
    utf8_carry: Vec<u8>,
    /// The shell reported that a command started and has not reported its
    /// end. Kept apart from the blocks, which output can make Woop forget
    /// (clearing the history, scrolling past it).
    command_running: bool,
    /// The working directory the shell reported in its last signed prompt
    /// mark (ADR 0022).
    current_directory: Option<String>,
    /// The lines of the summary a selection started on.
    fold_selected: Option<(i32, i32, usize)>,
    /// The last character given to the emulator, and how many times it
    /// came in a row.
    streak: (char, usize),
    /// What output may still cost by repeating characters, in cells.
    room: usize,
    /// How long the history was when the screen was last cleared: what is
    /// above that was on it, or before.
    cleared_at: usize,
    /// Lines of scrollback kept, at least.
    history_lines: usize,
    /// The line a selection started on, and how long the history was.
    selected_from: Option<(i32, usize)>,
}

/// Length of the incomplete UTF-8 character at the end of `bytes`: a lead
/// byte followed by fewer continuation bytes than it announces. Holding at
/// most three bytes back is always safe; invalid sequences are left to the
/// parser, which handles them when they are not split.
fn incomplete_utf8_suffix(bytes: &[u8]) -> usize {
    let tail = &bytes[bytes.len().saturating_sub(3)..];
    for (back, &byte) in tail.iter().rev().enumerate() {
        let needed = match byte {
            0x80..=0xbf => continue,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return 0,
        };
        let have = back + 1;
        return if have < needed { have } else { 0 };
    }
    0
}

/// Splits `bytes` into pieces of at most `size` bytes (more only if a single
/// character is longer), never cutting a UTF-8 character in two.
fn utf8_pieces(mut bytes: &[u8], size: usize) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        let mut end = bytes.len().min(size);
        if end < bytes.len() {
            let cut = incomplete_utf8_suffix(&bytes[..end]);
            if cut < end {
                end -= cut;
            }
        }
        let (piece, rest) = bytes.split_at(end);
        bytes = rest;
        Some(piece)
    })
}

/// Lines of scrollback kept, at least.
pub(crate) const HISTORY_LINES: usize = 10_000;

/// Screens that output may write by repeating characters (`CSI b`) before
/// it has to wait for more bytes.
const REPEAT_SCREENS: usize = 8;

/// Cells that each byte received lets output write that way: a line of a
/// wide window, for what asking for it takes.
const REPEAT_PER_BYTE: usize = 64;

/// The most that output may cost at once by repeating characters, in cells,
/// on a screen of `cells`.
fn most_room(cells: usize) -> usize {
    (REPEAT_SCREENS * cells).max(65_536)
}

/// Longest window title accepted from a program, in characters.
const MAX_TITLE_CHARS: usize = 256;

/// The history may grow this many lines past [`HISTORY_LINES`] before it is
/// trimmed back. Each trim also moves every block up, which costs a pass
/// over the block list, so trims are batched. The batch stays below the
/// emulator's cache of 1,000 spare rows: larger trims make it rotate and
/// reallocate the whole scrollback (measured: up to 68% slower output and
/// 30% more memory with a slack of 2,048).
pub(crate) const TRIM_SLACK: usize = 400;

/// Output is fed to the emulator in pieces of at most this many bytes, and
/// the history is checked after each one. Text adds at most one line per
/// byte, so with a limit of [`HISTORY_LINES`] + [`TRIM_SLACK`] + `FEED_CHUNK`
/// the emulator normally never drops history lines on its own and Woop knows
/// exactly how many it removed. Sequences that scroll many lines at once can
/// exceed that; the limit check in `update_history` then notices and forgets
/// the blocks.
const FEED_CHUNK: usize = 1024;

/// History limit given to the emulator.
const EMULATOR_HISTORY: usize = HISTORY_LINES + TRIM_SLACK + FEED_CHUNK;

impl Terminal {
    /// Creates an empty terminal of the given size.
    pub fn new(size: TerminalSize) -> Self {
        let size = size.clamped();
        let (sender, events) = mpsc::channel();
        let config = Config {
            scrolling_history: EMULATOR_HISTORY,
            // Programs may not read or write the clipboard (OSC 52): output
            // is untrusted, and a program that sets the clipboard decides
            // what the user pastes next. See ADR 0012.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let term = Term::new(config, &size, EventProxy { sender });
        Self {
            term,
            parser: Processor::new(),
            events,
            size,
            marks: MarkScanner::default(),
            blocks: BlockList::default(),
            history: 0,
            reflowed_unseen: false,
            utf8_carry: Vec::new(),
            command_running: false,
            current_directory: None,
            fold_selected: None,
            room: most_room(usize::from(size.rows) * usize::from(size.cols)),
            cleared_at: 0,
            streak: (char::default(), 0),
            history_lines: HISTORY_LINES,
            selected_from: None,
        }
    }

    /// Processes output produced by the process running in the terminal.
    pub fn advance(&mut self, bytes: &[u8]) {
        let most = most_room(self.term.columns() * self.term.screen_lines());
        self.room = (self.room + REPEAT_PER_BYTE * bytes.len()).min(most);
        if self.utf8_carry.is_empty() {
            self.advance_joined(bytes);
        } else {
            let mut joined = std::mem::take(&mut self.utf8_carry);
            joined.extend_from_slice(bytes);
            self.advance_joined(&joined);
        }
    }

    /// Processes output, keeping a character cut off at the end for the
    /// next call. The emulator's parser can skip up to two bytes, an ESC
    /// among them, when the second half of a split character is followed
    /// by more text, which would put it out of step with the mark scanner
    /// and change what is shown. With the incomplete end held back, whatever
    /// the parser still buffers (an invalid sequence before it) is always
    /// followed by a lead byte or ESC, which it handles like unsplit input.
    fn advance_joined(&mut self, bytes: &[u8]) {
        let (bytes, rest) = bytes.split_at(bytes.len() - incomplete_utf8_suffix(bytes));
        self.utf8_carry.extend_from_slice(rest);
        let now = Instant::now();
        let mut start = 0;
        let marks = self.marks.scan(bytes);
        let mut places = self.marks.take_places().into_iter();
        for FoundMark {
            end,
            mark,
            start: from,
        } in marks
        {
            if let Mark::Repeat(count) = mark {
                // The parser goes over every one of them, also those that
                // the guard drops. Its last byte is kept from it: the
                // sequence that follows takes the place of this one, with
                // no more than there is room for.
                self.feed(&bytes[start..end - 1]);
                let count = usize::from(count).min(self.room + MAX_RUN);
                self.feed(format!("\x1b[{count}b").as_bytes());
                start = end;
                continue;
            }
            match from {
                // The emulator does nothing with a mark but write it down
                // for a message that nobody reads. It is given an empty
                // sequence instead, which ends what came before it and
                // leaves it in the same state.
                Some(from) if from >= start => {
                    self.feed(&bytes[start..from]);
                    self.parse(b"\x1b\\");
                }
                _ => self.feed(&bytes[start..end]),
            }
            // Taken also where no block is kept, so they stay in step.
            let place = match mark {
                Mark::PromptStart => places.next().flatten(),
                _ => None,
            };
            match mark {
                Mark::OutputStart => {
                    self.command_running = true;
                    // Left on by what ran before, or printed: the command
                    // that starts now has not asked for it.
                    let mode = NamedPrivateMode::BracketedPaste.into();
                    Handler::unset_private_mode(&mut self.term, mode);
                }
                Mark::CommandFinished(_) | Mark::PromptStart => self.command_running = false,
                _ => {}
            }
            let alt_screen = self.term.mode().contains(TermMode::ALT_SCREEN);
            if mark == Mark::SequenceTooLong {
                // CAN cancels the sequence in the emulator, which would
                // otherwise keep buffering it for as long as output goes on.
                self.parse(&[0x18]);
            } else if mark == Mark::HistoryCleared {
                self.history_cleared(alt_screen);
            } else if !alt_screen {
                // Full-screen applications do not emit marks, and the
                // alternate screen has no history for blocks to live in.
                self.blocks.apply(mark, place, &self.term, now);
            }
            start = end;
        }
        self.feed(&bytes[start..]);
        // Each prompt reports where the shell is; one without a usable
        // directory leaves none known, rather than an earlier one.
        if let Some(directory) = self.marks.take_directory() {
            self.current_directory = directory;
        }
    }

    /// Forgets blocks after the output cleared the scrollback. The clear is
    /// detected in the stream itself, so it is noticed even when more output
    /// in the same read refills the history.
    fn history_cleared(&mut self, alt_screen: bool) {
        self.blocks.clear();
        if alt_screen {
            // The main screen's history is hidden; recount it on return.
            self.reflowed_unseen = true;
        } else {
            self.blocks.recount_history(&self.term);
            self.history = self.term.grid().history_size();
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for piece in utf8_pieces(bytes, FEED_CHUNK) {
            self.parse(piece);
            self.clamp_view();
            self.update_history(false);
        }
    }

    /// The only way output reaches the emulator, always through the guard:
    /// what ends a sequence makes it act too.
    fn parse(&mut self, bytes: &[u8]) {
        let streak = self.streak;
        let mut guard = Guard::new(&mut self.term, bytes.len(), &mut self.room, streak);
        self.parser.advance(&mut guard, bytes);
        // Synchronized updates (mode 2026) make the parser hold output
        // back until the program ends them, which a hostile program never
        // does. Woop draws once per pump anyway, so any update is ended
        // right away: output, marks and clears are then applied in the
        // order they arrive.
        if self.parser.sync_timeout().pending_timeout() {
            self.parser.stop_sync(&mut guard);
        }
        self.streak = guard.streak();
        if let Some(history) = guard.cleared {
            self.cleared_at = history;
        }
    }

    /// Keeps the view within the history. While the view is scrolled back,
    /// the emulator moves it along with new output but limits it by the
    /// history's capacity rather than its current size, so some output can
    /// push the view past the oldest line, and drawing would then read rows
    /// that do not exist.
    fn clamp_view(&mut self) {
        let grid = self.term.grid();
        let excess = grid.display_offset().saturating_sub(grid.history_size());
        if excess > 0 {
            let excess = i32::try_from(excess).unwrap_or(i32::MAX);
            self.term.scroll_display(Scroll::Delta(-excess));
        }
    }

    /// Trims the history back to [`HISTORY_LINES`] once it exceeds the slack,
    /// and keeps block positions in
    /// step with it.
    fn update_history(&mut self, resized: bool) {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            // The scrollback is hidden, but a resize still reflows it; catch
            // up once the alternate screen is closed.
            self.reflowed_unseen |= resized;
            return;
        }
        let reflowed = resized || std::mem::take(&mut self.reflowed_unseen);
        let history = self.term.grid().history_size();
        // The history only shrinks on its own when it is cleared (or when a
        // resize pulls lines back onto the screen), and it only reaches the
        // emulator's limit if lines may have been dropped without notice.
        // Either way, block positions can no longer be trusted.
        let lost = (!reflowed && history < self.history) || history >= EMULATOR_HISTORY;
        if lost {
            self.blocks.clear();
        }
        if reflowed || lost {
            self.fold_selected = None;
            self.selected_from = None;
            self.blocks.recount_history(&self.term);
            // A reflow moves rows in and out of the history: what was
            // cleared is no longer known.
            if reflowed && self.cleared_at > 0 {
                self.cleared_at = history;
            }
        } else if history > self.history {
            self.blocks.history_grew(&self.term, history - self.history);
        }
        if history > self.history_lines + TRIM_SLACK {
            let excess = history - self.history_lines;
            let removed = blocks::line_starts_in_top_rows(&self.term, excess);
            let grid = self.term.grid_mut();
            grid.update_history(self.history_lines);
            grid.update_history(EMULATOR_HISTORY);
            self.blocks.remove_top_lines(removed);
            // Where it started is no longer known; the emulator keeps it.
            self.fold_selected = None;
            self.selected_from = None;
            self.cleared_at = self.cleared_at.saturating_sub(excess);
        }
        self.history = self.term.grid().history_size();
        // Cleared, or pulled back onto the screen.
        self.cleared_at = self.cleared_at.min(self.history);
    }

    /// Keeps about `lines` of scrollback from now on, and never more than
    /// 10,000. What is more than that is forgotten at once.
    pub fn set_history_lines(&mut self, lines: usize) {
        self.history_lines = lines.min(HISTORY_LINES);
        self.update_history(false);
    }

    /// From now on, accepts only shell integration marks that carry `token`
    /// (ADR 0018), so that output cannot forge blocks or turn the command
    /// editor on and off. Call it before any output is processed.
    pub fn require_mark_token(&mut self, token: &MarkToken) {
        self.marks.require_token(token.as_str().as_bytes());
    }

    /// Changes the screen size, reflowing content as needed.
    pub fn resize(&mut self, size: TerminalSize) {
        let size = size.clamped();
        if size != self.size {
            self.term.resize(size);
            self.size = size;
            self.update_history(true);
        }
    }

    /// The working directory the shell reported with its last prompt, in a
    /// mark carrying the session token (ADR 0022): an absolute path, not
    /// checked to exist. `None` without shell integration.
    pub fn current_directory(&self) -> Option<&str> {
        self.current_directory.as_deref()
    }

    /// Whether the shell marked a prompt, on any screen: it is at one, unless
    /// [`Terminal::command_running`].
    pub fn prompted(&self) -> bool {
        self.marks.prompted()
    }

    /// Whether the shell of the last prompt ever asks to be told what is
    /// pasted (ADR 0051): if it does not, output that asked is not believed.
    pub fn prompt_takes_pastes(&self) -> bool {
        self.marks.takes_pastes()
    }

    /// Whether the shell reported that a command started and has not
    /// reported its end. Unlike the blocks, this survives output that clears
    /// the history or scrolls the command out of it, so it can guard closing
    /// a running command. Always `false` without shell integration.
    pub fn command_running(&self) -> bool {
        self.command_running
    }

    /// Returns the command blocks, oldest first. Blocks are only produced
    /// when the shell runs Woop's shell integration.
    pub fn blocks(&self) -> &[Block] {
        self.blocks.as_slice()
    }

    /// Returns the rows `block` spans, or `None` while a full-screen
    /// application is shown or once the block left the scrollback.
    pub fn block_rows(&self, block: &Block) -> Option<BlockRows> {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        self.blocks.rows(&self.term, block)
    }

    /// Number of lines in the scrollback above the screen. [`BlockRows`]
    /// count rows from the top of the scrollback, so `row - history_size` is
    /// a row's position relative to the top of the screen. Rows drawn on
    /// screen can differ once blocks are collapsed; use the blocks of
    /// [`Terminal::screen`] ([`crate::ScreenBlock`]) for on-screen positions.
    pub fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }

    /// Returns the current screen size.
    pub fn size(&self) -> TerminalSize {
        self.size
    }

    /// The last desktop notice (OSC 9 or 777) the program printed since the
    /// last call, without control characters and bounded like a title. Any
    /// output can print one: it is text to show and must never cause an
    /// action (ADR 0033).
    pub fn take_notice(&mut self) -> Option<String> {
        self.marks
            .take_notice()
            .map(|notice| sanitize_title(&notice))
            .filter(|notice| !notice.trim().is_empty())
    }

    /// Returns and clears the events produced since the last call.
    pub fn take_events(&mut self) -> Vec<TerminalEvent> {
        self.events.try_iter().collect()
    }

    /// Returns the cursor position on the visible screen.
    pub fn cursor(&self) -> CursorPosition {
        let point = self.term.grid().cursor.point;
        CursorPosition {
            row: usize::try_from(point.line.0).unwrap_or(0),
            col: point.column.0,
        }
    }

    /// Returns the visible screen as one string per row, without trailing
    /// whitespace.
    pub fn screen_lines(&self) -> Vec<String> {
        let grid = self.term.grid();
        (0..grid.screen_lines())
            .map(|row| {
                let line = &grid[Line(row as i32)];
                let mut text = String::with_capacity(grid.columns());
                for col in 0..grid.columns() {
                    let cell = &line[Column(col)];
                    if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                        continue;
                    }
                    text.push(cell.c);
                    if let Some(zero_width) = cell.zerowidth() {
                        text.extend(zero_width);
                    }
                }
                text.truncate(text.trim_end().len());
                text
            })
            .collect()
    }

    /// Returns the visible screen as text, with trailing empty rows removed.
    pub fn screen_text(&self) -> String {
        let mut lines = self.screen_lines();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// Returns a snapshot of the visible screen, for rendering.
    pub fn screen(&self) -> Screen {
        self.snapshot(Vec::new())
    }

    /// Replaces `screen` with a snapshot of the visible screen, using its
    /// memory.
    pub fn screen_into(&self, screen: &mut Screen) {
        *screen = self.snapshot(std::mem::take(&mut screen.cells));
    }

    fn snapshot(&self, cells: Vec<Cell>) -> Screen {
        let view = self.view();
        let cols = usize::from(self.size.cols);
        let mut screen = Screen::from_view(&self.term, &view, cols, cells);
        if !self.term.mode().contains(TermMode::ALT_SCREEN) {
            screen.blocks = self.blocks.visible(&self.term, &view);
            screen.awaiting_command = self.blocks.awaiting_command(&self.term);
            screen.command_prompt = self.blocks.command_prompt();
        }
        screen
    }

    /// Returns the id of the block whose command the shell is waiting for,
    /// with nothing typed into the shell's line yet. `None` without shell
    /// integration, while a command runs and on the alternate screen.
    pub fn awaiting_command(&self) -> Option<u64> {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        self.blocks.awaiting_command(&self.term)
    }

    /// Returns the id of the block whose prompt is shown, past the command
    /// start mark and before any output, as [`Screen::command_prompt`]
    /// reports it, without taking a snapshot.
    pub fn command_prompt(&self) -> Option<u64> {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        self.blocks.command_prompt()
    }

    /// The rows of the view: the grid lines in view, with collapsed blocks
    /// folded. Full-screen applications are always shown as they are.
    fn view(&self) -> Vec<ViewLine> {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            let rows = self.term.grid().screen_lines() as i32;
            return (0..rows).map(ViewLine::Grid).collect();
        }
        self.blocks.view(&self.term)
    }

    /// Collapses or expands the output of block `id` ([`Block::id`]), so a
    /// long output takes one row. Only finished blocks with at least two
    /// lines of output can be collapsed. Returns whether the block is now
    /// collapsed, or `None` if it cannot be.
    pub fn toggle_collapsed(&mut self, id: u64) -> Option<bool> {
        let collapsed = self.blocks.toggle_collapsed(id)?;
        // Selected text may now be hidden.
        self.term.selection = None;
        Some(collapsed)
    }

    /// Scrolls the view so that the previous (`direction < 0`) or next
    /// block's prompt is at the top. Returns whether there was one.
    pub fn jump_to_block(&mut self, direction: i32) -> bool {
        self.jump(direction, |_| true)
    }

    fn jump(&mut self, direction: i32, wanted: impl Fn(&Block) -> bool) -> bool {
        if self.term.mode().contains(TermMode::ALT_SCREEN) || direction == 0 {
            return false;
        }
        let grid = self.term.grid();
        let history = grid.history_size();
        let offset = grid.display_offset();
        // The first line in view, which folds put above the offset.
        let top = self.view().iter().find_map(|entry| entry.line());
        let view_top = top.map_or(history - offset, |line| {
            usize::try_from(line + history as i32).unwrap_or(0)
        });
        let prompts = self.blocks.prompt_rows(&self.term, wanted);
        let target = if direction < 0 {
            prompts.iter().rev().find(|&&row| row < view_top)
        } else {
            prompts.iter().find(|&&row| row > view_top)
        };
        let Some(&row) = target else {
            return false;
        };
        self.scroll_to_row(row);
        true
    }

    /// Scrolls so that the prompt of block `id` ([`Block::id`]) is at the
    /// top, expanding the block. Returns whether it exists and is shown.
    pub fn go_to_block(&mut self, id: u64) -> bool {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        self.blocks.expand(id);
        let rows = self
            .blocks
            .prompt_rows(&self.term, |block| block.id() == id);
        let Some(&row) = rows.first() else {
            return false;
        };
        self.scroll_to_row(row);
        true
    }

    /// Puts `row`, counted from the top of the scrollback, at the top of the
    /// view, as far as there is text below it.
    fn scroll_to_row(&mut self, row: usize) {
        let grid = self.term.grid();
        let new_offset = grid.history_size().saturating_sub(row);
        let delta = new_offset as i64 - grid.display_offset() as i64;
        let delta = i32::try_from(delta).unwrap_or(0);
        self.term.scroll_display(Scroll::Delta(delta));
    }

    /// The command line of block `id` ([`Block::id`]) as it is displayed
    /// now, for copying: hidden text is left out and the length is limited.
    /// `None` if the block no longer exists or has no command.
    pub fn block_command(&self, id: u64) -> Option<String> {
        self.blocks.command_text(&self.term, id)
    }

    /// Selects the output of block `id` ([`Block::id`]), so it can be
    /// copied. Returns whether the block has any output to select.
    pub fn select_block_output(&mut self, id: u64) -> bool {
        let Some(block) = self.blocks.get(id) else {
            return false;
        };
        let Some(rows) = self.blocks.rows(&self.term, block) else {
            return false;
        };
        let Some(output) = rows.output else {
            return false;
        };
        let grid = self.term.grid();
        let history = grid.history_size();
        let last_row = history + grid.screen_lines() - 1;
        let end = rows.end.unwrap_or(last_row + 1);
        if end <= output {
            return false;
        }
        let line = |row: usize| Line(row as i32 - history as i32);
        let mut selection = Selection::new(
            SelectionType::Lines,
            Point::new(line(output), Column(0)),
            Side::Left,
        );
        selection.update(Point::new(line(end - 1), Column(0)), Side::Right);
        self.term.selection = Some(selection);
        true
    }

    /// Returns the input modes requested by the running application.
    pub fn mode(&self) -> TerminalMode {
        let mode = self.term.mode();
        TerminalMode {
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
        }
    }

    /// Scrolls the view through history. Positive values scroll up, towards
    /// older output.
    pub fn scroll(&mut self, lines: i32) {
        // With collapsed blocks, each fold counts as one row, so every step
        // moves what is shown.
        if !self.term.mode().contains(TermMode::ALT_SCREEN)
            && let Some(offset) = self.blocks.scroll_offset_after(&self.term, lines)
        {
            let current = self.term.grid().display_offset();
            let delta = i32::try_from(offset as i64 - current as i64).unwrap_or(0);
            self.term.scroll_display(Scroll::Delta(delta));
            return;
        }
        self.term.scroll_display(Scroll::Delta(lines));
    }

    /// Scrolls the view back to the most recent output.
    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    /// Returns how many lines the view is scrolled back into history.
    pub fn scroll_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// Starts a new selection at `point`, replacing any previous one. On the
    /// summary of a collapsed block, all that it stands for is selected.
    pub fn start_selection(&mut self, kind: SelectionKind, point: SelectionPoint) {
        let kind = match kind {
            SelectionKind::Simple => SelectionType::Simple,
            SelectionKind::Word => SelectionType::Semantic,
            SelectionKind::Line => SelectionType::Lines,
            SelectionKind::Block => SelectionType::Block,
        };
        let history = self.term.grid().history_size();
        let fold = self.fold_at(point.row);
        let (point, side) = self.grid_point(point);
        self.selected_from = Some((point.line.0, history));
        self.fold_selected = fold.map(|(first, until)| (first, until, history));
        if let Some(fold) = fold {
            self.select_lines(fold.0, fold.1);
            return;
        }
        self.term.selection = Some(Selection::new(kind, point, side));
    }

    /// Moves the end of the current selection to `point`. Does nothing if
    /// there is no selection.
    pub fn extend_selection(&mut self, point: SelectionPoint) {
        // Output took it away: there is nothing to extend.
        if self.term.selection.is_none() {
            return;
        }
        let target = self.fold_at(point.row);
        let (mut end, mut side) = self.grid_point(point);
        let last = Column(self.term.grid().columns().saturating_sub(1));
        // Output may have moved it up since.
        let history = self.term.grid().history_size();
        let selected = self.fold_selected.map(|(first, until, then)| {
            let up = i32::try_from(history.saturating_sub(then)).unwrap_or(0);
            (first - up, until - up)
        });
        let start = match selected {
            // What the selection started at, from its other end.
            Some((first, until)) if end.line.0 < first => Some((Line(until), last, Side::Right)),
            Some((first, until)) => {
                if target == Some((first, until)) {
                    self.select_lines(first, until);
                    return;
                }
                Some((Line(first), Column(0), Side::Left))
            }
            None => None,
        };
        // A summary is selected whole, from the side it is come to.
        if let Some((first, until)) = target {
            let from_above = self.selected_from.is_none_or(|(line, then)| {
                let up = i32::try_from(history.saturating_sub(then)).unwrap_or(0);
                line - up < first
            });
            (end, side) = if from_above {
                (Point::new(Line(until), last), Side::Right)
            } else {
                (Point::new(Line(first), Column(0)), Side::Left)
            };
        }
        if let Some((line, column, start_side)) = start {
            let point = Point::new(line, column);
            self.term.selection = Some(Selection::new(SelectionType::Simple, point, start_side));
        }
        if let Some(selection) = &mut self.term.selection {
            selection.update(end, side);
        }
    }

    /// The grid lines the row of the view stands for, if it is the summary
    /// of a collapsed block.
    fn fold_at(&self, row: usize) -> Option<(i32, i32)> {
        match self.view().get(row)? {
            ViewLine::Folded { first, hidden } => {
                let hidden = i32::try_from(*hidden).ok()?;
                Some((*first, first + hidden - 1))
            }
            _ => None,
        }
    }

    fn select_lines(&mut self, first: i32, until: i32) {
        let last = Column(self.term.grid().columns().saturating_sub(1));
        let start = Point::new(Line(first), Column(0));
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(Point::new(Line(until), last), Side::Right);
        self.term.selection = Some(selection);
    }

    /// The rows above the view, at most `count` and the last one nearest to
    /// it, to show where the view leaves room. None on the alternate screen,
    /// with collapsed blocks or while scrolled back.
    pub fn rows_above(&self, count: usize) -> Option<Screen> {
        let grid = self.term.grid();
        let alt_screen = self.term.mode().contains(TermMode::ALT_SCREEN);
        if count == 0
            || alt_screen
            || grid.display_offset() > 0
            || count > grid.history_size().saturating_sub(self.cleared_at)
            || self.blocks().iter().any(Block::is_collapsed)
        {
            return None;
        }
        let count = i32::try_from(count).ok()?;
        let view: Vec<ViewLine> = (-count..0).map(ViewLine::Grid).collect();
        Some(Screen::from_view(
            &self.term,
            &view,
            usize::from(self.size.cols),
            Vec::new(),
        ))
    }

    /// Removes the current selection.
    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    /// Returns whether any text is selected.
    pub fn has_selection(&self) -> bool {
        self.term
            .selection
            .as_ref()
            .is_some_and(|selection| !selection.is_empty())
    }

    /// Returns the selected text, or `None` if nothing is selected.
    ///
    /// Rows joined by wrapping are copied as one line, and trailing
    /// whitespace at the end of each line is removed.
    pub fn selection_text(&self) -> Option<String> {
        if !self.has_selection() {
            return None;
        }
        // Woop's own walk: the emulator's reads the row above when the last
        // one selected ends in the spacer of a wide character that did not
        // fit, which puts in the clipboard text that was not selected.
        let selection = self.term.selection.as_ref()?;
        let range = selection.to_range(&self.term)?;
        let grid = self.term.grid();
        let last_column = grid.columns().saturating_sub(1);
        let mut text = String::new();
        for line in range.start.line.0..=range.end.line.0 {
            let (first, last) = (line == range.start.line.0, line == range.end.line.0);
            let start = if first || range.is_block {
                range.start.column.0
            } else {
                0
            };
            let end = if last || range.is_block {
                range.end.column.0.min(last_column)
            } else {
                last_column
            };
            let wrapped = self.push_cells(&mut text, Line(line), start, end);
            if range.is_block {
                text.truncate(text.trim_end_matches(' ').len());
            }
            if !last && (range.is_block || !wrapped) {
                text.push('\n');
            }
        }
        // A drag that ends on a blank row takes no line break with it, which
        // would run a command when pasted.
        if !range.is_block && text.ends_with('\n') {
            text.pop();
        }
        if selection.ty == SelectionType::Lines {
            text.push('\n');
        }
        Some(text).filter(|text| !text.is_empty())
    }

    /// Adds the text of columns `start` to `end` of `line`, without the
    /// blanks that end it. Returns whether the next row continues it.
    fn push_cells(&self, text: &mut String, line: Line, start: usize, end: usize) -> bool {
        let grid = self.term.grid();
        let row = &grid[line];
        // A block selection can start past the last column.
        if start > end || start >= grid.columns() {
            return false;
        }
        let spacer = |col: usize| row[Column(col)].flags.contains(Flags::WIDE_CHAR_SPACER);
        // The right half of a wide character selects all of it.
        let start = if start > 0 && spacer(start) {
            start - 1
        } else {
            start
        };
        let used = (0..grid.columns())
            .rev()
            .find(|&col| row[Column(col)].c != ' ' || row[Column(col)].zerowidth().is_some())
            .map_or(0, |col| col + 1);
        let wrapped = row[Column(grid.columns() - 1)]
            .flags
            .contains(Flags::WRAPLINE);
        let used = if wrapped { grid.columns() } else { used };
        let mut tab = false;
        for col in start..used.min(end + 1) {
            let cell = &row[Column(col)];
            // A tab is followed by blanks up to the next stop.
            if tab && cell.c == ' ' && col % 8 != 0 {
                continue;
            }
            tab = cell.c == '\t';
            let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
            if !cell.flags.intersects(spacers) {
                text.push(cell.c);
                text.extend(cell.zerowidth().into_iter().flatten());
            }
        }
        wrapped
    }

    /// Goes to the previous (negative) or next match of `query` in the
    /// screen and the scrollback, from the selected one or else from the
    /// bottom, around the ends: selects it and brings it into view,
    /// expanding the block that hides it. Walks everything kept, so it is
    /// only for the user to ask for, never for output.
    pub fn find(&mut self, query: &Query, direction: i32) -> Found {
        let from = self
            .term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&self.term))
            .map(|range| (range.start.line, range.start.column.0));
        // Only the matches that may be the answer are kept: output decides
        // how many there are, and how long a line that wraps is.
        type Place = (usize, Point, Point);
        let (mut first, mut last, mut before, mut after) =
            (None::<Place>, None::<Place>, None::<Place>, None::<Place>);
        let mut total = 0;
        let grid = self.term.grid();
        let last_column = Column(grid.columns() - 1);
        let mut matcher = Matcher::new(query);
        for line in grid.topmost_line().0..=grid.bottommost_line().0 {
            let line = Line(line);
            let row = &grid[line];
            for col in 0..grid.columns() {
                let cell = &row[Column(col)];
                let spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
                if cell.flags.intersects(spacer) {
                    continue;
                }
                // What is not shown is not found.
                let hidden = cell.flags.contains(Flags::HIDDEN);
                let wide = usize::from(cell.flags.contains(Flags::WIDE_CHAR));
                let ch = if hidden { ' ' } else { cell.c };
                let place = Point::new(line, Column(col));
                let Some((start, mut end)) = matcher.next(place, ch) else {
                    continue;
                };
                end.column = (end.column + wide).min(last_column);
                let place = (total, start, end);
                total += 1;
                if let Some(from) = from {
                    let at = (start.line, start.column.0);
                    if at < from {
                        before = Some(place);
                    } else if at > from && after.is_none() {
                        after = Some(place);
                    }
                }
                first.get_or_insert(place);
                last = Some(place);
            }
            if !row[last_column].flags.contains(Flags::WRAPLINE) {
                matcher.restart();
            }
        }
        self.term.selection = None;
        let found = match (from, direction < 0) {
            (None, true) => last,
            (None, false) => first,
            (Some(_), true) => before.or(last),
            (Some(_), false) => after.or(first),
        };
        let Some((index, start, end)) = found else {
            return Found::default();
        };
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        self.term.selection = Some(selection);
        if !self.term.mode().contains(TermMode::ALT_SCREEN) {
            self.blocks.expand_at(&self.term, start.line.0);
        }
        self.show_line(start.line.0);
        Found {
            index: index + 1,
            total,
        }
    }

    /// Scrolls so that grid line `line` is in view, if it is not.
    fn show_line(&mut self, line: i32) {
        if self.view().iter().any(|entry| entry.line() == Some(line)) {
            return;
        }
        let grid = self.term.grid();
        let above = grid.screen_lines() as i32 / 3;
        let offset = (above - line).clamp(0, grid.history_size() as i32);
        let delta = offset - grid.display_offset() as i32;
        self.term.scroll_display(Scroll::Delta(delta));
    }

    /// The text of the view as it is shown, with folds and scrolling.
    #[cfg(test)]
    pub(crate) fn screen_text_shown(&self) -> String {
        let screen = self.screen();
        (0..screen.rows)
            .flat_map(|row| screen.row(row).iter().map(|cell| cell.ch).chain(['\n']))
            .collect()
    }

    /// Scrolls to the previous (negative) or next command that failed, if
    /// any. Returns whether it did.
    pub fn jump_to_failed(&mut self, direction: i32) -> bool {
        self.jump(direction, |block| {
            block.exit_code().is_some_and(|code| code != 0)
        })
    }

    /// Converts a point on the visible screen into a grid point, taking the
    /// scroll position into account.
    fn grid_point(&self, point: SelectionPoint) -> (Point, Side) {
        let grid = self.term.grid();
        let view = self.view();
        let row = point.row.min(view.len().saturating_sub(1));
        let col = point.col.min(grid.columns() - 1);
        // Rows of the view map to grid lines through the folds; blank rows
        // below the text map to the last line.
        let line = view[..=row]
            .iter()
            .rev()
            .find_map(|entry| entry.line())
            .unwrap_or(row as i32 - grid.display_offset() as i32);
        let line = Line(line);
        let side = if point.right_half {
            Side::Right
        } else {
            Side::Left
        };
        (Point::new(line, Column(col)), side)
    }
}

/// Input modes requested by the application running in the terminal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminalMode {
    /// Cursor keys send application sequences (`ESC O A` instead of `ESC [ A`).
    pub app_cursor: bool,
    /// Pasted text must be wrapped in bracketed paste markers.
    pub bracketed_paste: bool,
    /// The alternate screen is active, as in full-screen applications.
    pub alt_screen: bool,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal")
            .field("size", &self.size)
            .field("cursor", &self.cursor())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(rows: u16, cols: u16) -> Terminal {
        Terminal::new(TerminalSize::new(rows, cols))
    }

    #[test]
    fn a_prompt_without_a_directory_forgets_the_previous_one() {
        let token = MarkToken::generate();
        let mut term = terminal(4, 40);
        term.require_mark_token(&token);
        let root = if cfg!(windows) { "C:%5Cproj" } else { "/proj" };
        let token = token.as_str();
        term.advance(format!("\x1b]133;A;woop={token};cwd={root}\x07$ ").as_bytes());
        assert!(term.current_directory().is_some());

        // The shell moved somewhere it could not report: new panes must
        // not open in the old directory.
        term.advance(format!("\x1b]133;A;woop={token}\x07$ ").as_bytes());
        assert_eq!(term.current_directory(), None);
    }

    #[test]
    fn prompt_state_without_a_snapshot_matches_the_snapshot() {
        // Hidden panes read these instead of taking a snapshot.
        let mut term = terminal(4, 40);
        let check = |term: &Terminal| {
            let screen = term.screen();
            assert_eq!(term.command_prompt(), screen.command_prompt);
            assert_eq!(term.awaiting_command(), screen.awaiting_command);
        };
        check(&term);
        term.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        assert!(term.command_prompt().is_some());
        check(&term);
        term.advance(b"\x1b[?1049h");
        assert_eq!(term.command_prompt(), None, "none on the alternate screen");
        check(&term);
        term.advance(b"\x1b[?1049l\x1b]133;C\x07output\r\n");
        check(&term);
    }

    #[test]
    fn writes_plain_text() {
        let mut term = terminal(4, 20);
        term.advance(b"hello\r\nworld");

        assert_eq!(term.screen_text(), "hello\nworld");
        assert_eq!(term.cursor(), CursorPosition { row: 1, col: 5 });
    }

    #[test]
    fn ignores_color_sequences_in_text() {
        let mut term = terminal(2, 20);
        term.advance(b"\x1b[1;31mred\x1b[0m plain");

        assert_eq!(term.screen_lines()[0], "red plain");
    }

    #[test]
    fn wraps_long_lines() {
        let mut term = terminal(3, 5);
        term.advance(b"abcdefgh");

        assert_eq!(term.screen_lines(), ["abcde", "fgh", ""]);
    }

    #[test]
    fn clears_screen_and_moves_cursor() {
        let mut term = terminal(3, 10);
        term.advance(b"old text\x1b[2J\x1b[2;3Hnew");

        assert_eq!(term.screen_lines(), ["", "  new", ""]);
        assert_eq!(term.cursor(), CursorPosition { row: 1, col: 5 });
    }

    #[test]
    fn handles_wide_characters() {
        let mut term = terminal(1, 10);
        term.advance("日本".as_bytes());

        assert_eq!(term.screen_lines()[0], "日本");
        assert_eq!(term.cursor().col, 4);
    }

    #[test]
    fn reports_title_changes() {
        let mut term = terminal(2, 10);
        term.advance(b"\x1b]0;woop\x07");

        assert_eq!(term.take_events(), [TerminalEvent::Title("woop".into())]);
        assert!(term.take_events().is_empty());
    }

    #[test]
    fn answers_cursor_position_queries() {
        let mut term = terminal(5, 10);
        term.advance(b"\x1b[3;4H\x1b[6n");

        assert_eq!(
            term.take_events(),
            [TerminalEvent::Reply("\x1b[3;4R".into())]
        );
    }

    #[test]
    fn an_endless_sequence_is_cut_off() {
        // The parser buffers OSC payloads without limit; an unterminated
        // one would grow memory for as long as the output continues. A
        // control character between ESC and `]` must not hide it.
        for start in [
            "\x1b]0;",
            "\x1b\x00]0;",
            "\x1b\r]0;",
            "\x1b\x7f]0;",
            "\x1b\u{e9}]0;",
            "\x1b]0;t\x1b\x7f]0;",
        ] {
            let mut term = terminal(3, 20);
            let endless = format!("{start}{}", "x".repeat(200 * 1024));
            term.advance(endless.as_bytes());
            term.advance(b"\r\nvisible");

            assert!(term.screen_text().contains("visible"), "{start:?}");
        }
    }

    #[test]
    fn output_is_never_held_back() {
        // A synchronized update that never ends would hide all further
        // output, including what the user types.
        let mut term = terminal(3, 20);
        term.advance(b"\x1b[?2026hvisible");

        assert!(term.screen_text().contains("visible"));
    }

    #[test]
    fn window_titles_are_bounded_and_printable() {
        let mut term = terminal(2, 10);
        let long = "t".repeat(10_000);
        term.advance(format!("\x1b]0;a\x7fb\u{9b}\u{202e}\u{200b}c{long}\x07").as_bytes());

        let events = term.take_events();
        let [TerminalEvent::Title(title)] = events.as_slice() else {
            panic!("expected one title, got {events:?}");
        };
        assert!(title.starts_with("abc"));
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS);
        assert!(!title.chars().any(char::is_control));
    }

    #[test]
    fn a_mode_left_on_is_not_that_of_the_next_command() {
        for end in ["\x07", "\x1b\\"] {
            let mut terminal = Terminal::new(TerminalSize::new(5, 20));
            terminal.advance(b"\x1b[?2004h");
            assert!(terminal.mode().bracketed_paste);
            terminal.advance(format!("\x1b]133;C{end}x").as_bytes());
            assert!(!terminal.mode().bracketed_paste);
            assert_eq!(terminal.screen_text().trim_end(), "x");
            terminal.advance(b"\x1b[?2004h");
            assert!(terminal.mode().bracketed_paste, "the command's own");
        }
    }

    #[test]
    fn a_cell_keeps_a_bounded_number_of_marks() {
        let stored = |terminal: &Terminal, column: usize| {
            let cell = &terminal.term.grid()[Line(0)][Column(column)];
            cell.zerowidth().map_or(0, <[char]>::len)
        };
        let most = crate::screen::MAX_COMBINING;
        let mut terminal = Terminal::new(TerminalSize::new(3, 4));
        terminal.advance(format!("a{}b", "\u{301}".repeat(5_000)).as_bytes());
        assert_eq!((stored(&terminal, 0), stored(&terminal, 1)), (most, 0));
        assert_eq!(terminal.screen().cell(0, 1).ch, 'b');
        // Coming back to it, one at a time.
        for _ in 0..50 {
            terminal.advance("\x1b[1;2H\u{301}".as_bytes());
        }
        assert_eq!(stored(&terminal, 0), most);
        // Over a wide character, and over the last one of a row.
        let mut terminal = Terminal::new(TerminalSize::new(3, 4));
        terminal.advance(format!("日{0}日{0}", "\u{301}".repeat(50)).as_bytes());
        assert_eq!((stored(&terminal, 0), stored(&terminal, 2)), (most, most));
        // What is not a mark goes on after a full cell.
        terminal.advance("é日".as_bytes());
        assert_eq!(terminal.screen().cell(1, 0).ch, 'é');
        assert_eq!(terminal.screen().cell(1, 1).ch, '日');
    }

    #[test]
    fn repeating_a_character_costs_what_the_screen_can_show() {
        let size = TerminalSize::new(24, 80);
        let mut terminal = Terminal::new(size);
        // A few bytes that ask for over six million characters.
        terminal.advance(format!("a{}", "\x1b[65535b".repeat(100)).as_bytes());
        assert!(terminal.term.grid().history_size() < 1_000);
        let mut terminal = Terminal::new(size);
        let pairs = "a\x1b[65535bb\x1b[65535b".repeat(40);
        terminal.advance(pairs.as_bytes());
        assert!(terminal.term.grid().history_size() < 1_200);
        // Text after it, in the same piece, stays whole.
        let mut terminal = Terminal::new(size);
        let abuse = "a\x1b[65535b\r\nbookkeeper ---- 1000";
        terminal.advance(abuse.as_bytes());
        assert!(terminal.screen_text().contains("bookkeeper ---- 1000"));
        // What programs draw with it is drawn whole.
        let mut terminal = Terminal::new(size);
        let lines = "=\x1b[79b\r\n".repeat(23);
        terminal.advance(format!("{lines}text after").as_bytes());
        let text = terminal.screen_text();
        assert_eq!(text.matches('=').count(), 23 * 80);
        assert!(text.contains("text after"));
        // Text that repeats a character is not touched, however long.
        let mut terminal = Terminal::new(size);
        terminal.advance("x".repeat(80 * 2_000).as_bytes());
        assert_eq!(terminal.term.grid().history_size(), 2_000 - 24);
    }

    #[test]
    fn the_prompt_says_whether_its_shell_takes_pastes() {
        let mut terminal = Terminal::new(TerminalSize::new(5, 20));
        assert!(terminal.prompt_takes_pastes());
        for (mark, takes) in [
            ("A;woop=1;paste=no;cwd=/a", false),
            ("A;woop=1;cwd=/paste=no", true),
            ("A;paste=no", false),
            ("B;paste=no", false),
            ("A", true),
        ] {
            terminal.advance(format!("\x1b]133;{mark}\x07").as_bytes());
            assert_eq!(terminal.prompt_takes_pastes(), takes, "{mark}");
        }
    }

    #[test]
    fn going_back_by_tabs_costs_at_most_the_screen() {
        // Without stops, the emulator would look for each of 65,535 of them.
        let mut terminal = Terminal::new(TerminalSize::new(24, 500));
        let output = format!("\x1b[3g\x1b[1;9999H{}", "\x1b[65535Z".repeat(1_000));
        let start = std::time::Instant::now();
        terminal.advance(output.as_bytes());
        assert!(start.elapsed() < std::time::Duration::from_secs(20));
        // As far as a whole row of stops, it goes back the same.
        for count in [1, 2, 9, 10, 11, 500] {
            let mut terminal = Terminal::new(TerminalSize::new(3, 80));
            terminal.advance(format!("\x1b[1;80H\x1b[{count}Z").as_bytes());
            let column = terminal.term.grid().cursor.point.column.0;
            assert_eq!(column, 72usize.saturating_sub(8 * (count - 1)), "{count}");
            terminal.advance(format!("\x1b[1;1H\x1b[{count}I").as_bytes());
            let column = terminal.term.grid().cursor.point.column.0;
            assert_eq!(column, (8 * count).min(79), "{count}");
        }
    }

    #[test]
    fn titles_and_links_do_not_pile_up() {
        let mut terminal = Terminal::new(TerminalSize::new(3, 80));
        let long = "t".repeat(60_000);
        terminal.advance(format!("\x1b]2;{long}\x07\x1b[22t\x1b]2;x\x07").as_bytes());
        let _ = terminal.take_events();
        // What was put aside comes back, cut.
        terminal.advance(b"\x1b[23t");
        let events = terminal.take_events();
        let titles: Vec<usize> = events.iter().filter_map(title_length).collect();
        assert_eq!(titles, [MAX_TITLE_CHARS]);
        terminal.advance(b"\x1b]8;;https://example.com/a\x07link\x1b]8;;\x07");
        let row = &terminal.term.grid()[Line(0)];
        assert!((0..4).all(|column| row[Column(column)].hyperlink().is_none()));
        assert!(terminal.screen_text().contains("link"));
    }

    fn title_length(event: &TerminalEvent) -> Option<usize> {
        match event {
            TerminalEvent::Title(title) => Some(title.chars().count()),
            _ => None,
        }
    }

    /// A terminal with a collapsed block between two others.
    fn folded() -> Terminal {
        let mut terminal = Terminal::new(TerminalSize::new(12, 20));
        for (name, lines) in [
            ("one", "a\r\n"),
            ("two", "b1\r\nb2\r\nb3\r\n"),
            ("three", "c\r\n"),
        ] {
            let run = format!(
                "\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n\x1b]133;C\x07{lines}\x1b]133;D;0\x07"
            );
            terminal.advance(run.as_bytes());
        }
        let id = terminal.blocks()[1].id();
        assert_eq!(terminal.toggle_collapsed(id), Some(true));
        terminal
    }

    #[test]
    fn selecting_the_summary_of_a_block_selects_what_it_stands_for() {
        let row_of = |terminal: &Terminal, text: &str| {
            let shown = terminal.screen_text_shown();
            let row = shown.lines().position(|line| line.contains(text));
            row.unwrap_or_else(|| panic!("{text} in {shown}"))
        };
        let mut terminal = folded();
        let (first, fold, last) = (
            row_of(&terminal, "$ one"),
            row_of(&terminal, "hidden"),
            row_of(&terminal, "$ three"),
        );
        for kind in [
            SelectionKind::Simple,
            SelectionKind::Word,
            SelectionKind::Line,
        ] {
            terminal.start_selection(kind, SelectionPoint::new(fold, 3));
            assert_eq!(terminal.selection_text().as_deref(), Some("b1\nb2\nb3"));
        }
        // A drag inside it, below it and above it.
        terminal.extend_selection(SelectionPoint::new(fold, 9));
        assert_eq!(terminal.selection_text().as_deref(), Some("b1\nb2\nb3"));
        terminal.extend_selection(right(last, 4));
        assert_eq!(
            terminal.selection_text().as_deref(),
            Some("b1\nb2\nb3\n$ thr")
        );
        terminal.extend_selection(SelectionPoint::new(fold - 1, 2));
        assert_eq!(
            terminal.selection_text().as_deref(),
            Some("two\nb1\nb2\nb3")
        );
        // Coming to it from above, and from below.
        terminal.start_selection(SelectionKind::Simple, SelectionPoint::new(first, 2));
        terminal.extend_selection(SelectionPoint::new(fold, 1));
        let text = terminal.selection_text().expect("selected");
        assert!(text.starts_with("one\n") && text.ends_with("b3"), "{text}");
        terminal.start_selection(SelectionKind::Simple, right(last, 4));
        terminal.extend_selection(SelectionPoint::new(fold, 9));
        let text = terminal.selection_text().expect("selected");
        assert!(
            text.starts_with("b1\n") && text.ends_with("$ thr"),
            "{text}"
        );
    }

    #[test]
    fn rows_above_the_view_are_shown_only_at_the_bottom_of_a_plain_history() {
        let mut terminal = Terminal::new(TerminalSize::new(3, 10));
        terminal.advance(b"1\r\n2\r\n3\r\n4\r\n5");
        let above = terminal.rows_above(2).expect("there");
        assert_eq!(
            (above.rows, above.cell(0, 0).ch, above.cell(1, 0).ch),
            (2, '1', '2')
        );
        assert!(terminal.rows_above(0).is_none());
        assert!(terminal.rows_above(3).is_none(), "more than there are");
        terminal.scroll(1);
        assert!(terminal.rows_above(1).is_none());
        terminal.scroll_to_bottom();
        terminal.advance(b"\x1b[?1049h");
        assert!(terminal.rows_above(1).is_none());
    }

    #[test]
    fn a_hidden_cursor_still_has_its_row() {
        let mut terminal = Terminal::new(TerminalSize::new(4, 10));
        terminal.advance(b"a\r\n\r\n\x1b[?25l");
        let screen = terminal.screen();
        assert_eq!((screen.cursor, screen.cursor_row), (None, Some(2)));
    }

    #[test]
    fn where_a_command_starts_counts_while_its_prompt_is_there() {
        let mut terminal = Terminal::new(TerminalSize::new(4, 20));
        terminal.advance(b"\x1b]133;A\x07dir> \x1b]133;B\x07ls\r\n\x1b]133;C\x07");
        let input = |terminal: &Terminal| terminal.screen().blocks[0].input;
        assert_eq!(input(&terminal), Some((0, 5)));
        // The same text again, and other text.
        terminal.advance(b"\x1b[1;1Hdir> ");
        assert_eq!(input(&terminal), Some((0, 5)));
        terminal.advance(b"\x1b[1;1Hprogress 50%");
        assert_eq!(input(&terminal), None);
    }

    #[test]
    fn the_history_kept_can_be_made_shorter_and_longer_again() {
        let mut terminal = Terminal::new(TerminalSize::new(5, 20));
        let lines = |terminal: &Terminal| terminal.history_size();
        terminal.advance("x\r\n".repeat(8_000).as_bytes());
        terminal.set_history_lines(1_000);
        assert_eq!(lines(&terminal), 1_000);
        terminal.advance("x\r\n".repeat(5_000).as_bytes());
        assert!(lines(&terminal) <= 1_000 + TRIM_SLACK);
        terminal.set_history_lines(1_000_000);
        terminal.advance("x\r\n".repeat(30_000).as_bytes());
        assert!((HISTORY_LINES..=HISTORY_LINES + TRIM_SLACK).contains(&lines(&terminal)));
        // On the other screen it waits: the history is hidden.
        terminal.advance(b"\x1b[?1049h");
        terminal.set_history_lines(2_000);
        terminal.advance(b"\x1b[?1049lx");
        assert!(lines(&terminal) <= 2_000 + TRIM_SLACK);
        // Blocks stay where they are.
        let mut terminal = Terminal::new(TerminalSize::new(5, 20));
        terminal.advance("x\r\n".repeat(3_000).as_bytes());
        terminal
            .advance(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07");
        terminal.set_history_lines(1_000);
        let id = terminal.blocks()[0].id();
        assert_eq!(terminal.block_command(id).as_deref(), Some("ls"));
        assert_eq!(terminal.screen().blocks[0].prompt_row, Some(2));
    }

    #[test]
    fn a_snapshot_that_uses_the_memory_of_another_is_the_same() {
        let mut terminal = Terminal::new(TerminalSize::new(5, 20));
        terminal.advance("\x1b[41mred e\u{301}\x1b[0m 日本\r\n".as_bytes());
        let mut screen = terminal.screen();
        for output in [
            "\x1b[2J\x1b[Hshort",
            "\x1b[?25l",
            "\x1b[?1049h\x1b[42mother",
        ] {
            terminal.advance(output.as_bytes());
            terminal.screen_into(&mut screen);
            assert_eq!(screen, terminal.screen());
        }
        for size in [TerminalSize::new(9, 7), TerminalSize::new(2, 60)] {
            terminal.resize(size);
            terminal.screen_into(&mut screen);
            assert_eq!(screen, terminal.screen());
        }
    }

    #[test]
    fn what_was_cleared_does_not_come_back_above_the_screen() {
        let old = "old\r\n".repeat(1_000);
        for clear in ["\x1b[2J\x1b[H", "\x1b[H\x1b[J", "\x1b[H\x1b[2J"] {
            let mut terminal = Terminal::new(TerminalSize::new(10, 20));
            terminal.advance(old.as_bytes());
            assert!(terminal.rows_above(3).is_some());
            terminal.advance(clear.as_bytes());
            for count in 1..4 {
                assert!(terminal.rows_above(count).is_none(), "{clear:?}");
            }
            // Until what is above is what was printed since.
            terminal.advance("new\r\n".repeat(12).as_bytes());
            assert!(terminal.rows_above(3).is_some(), "{clear:?}");
            assert!(terminal.rows_above(4).is_none(), "{clear:?}");
            // Also after the history was made shorter.
            terminal.set_history_lines(5);
            assert!(terminal.rows_above(3).is_some(), "{clear:?}");
            assert!(terminal.rows_above(4).is_none(), "{clear:?}");
        }
        // Line editors clear what is below the cursor at each key.
        let mut terminal = Terminal::new(TerminalSize::new(10, 20));
        terminal.advance(old.as_bytes());
        terminal.advance(b"$ \x1b[J");
        assert!(terminal.rows_above(3).is_some());
        // All of it, with the history.
        terminal.advance(b"\x1bc");
        assert!(terminal.rows_above(1).is_none());
        // Cleared, then a full-screen program clears its own screen.
        let mut terminal = Terminal::new(TerminalSize::new(10, 20));
        terminal.advance(old.as_bytes());
        terminal.advance(b"\x1b[H\x1b[2J");
        for step in [&b"\x1b[?1049h"[..], b"\x1b[2J", b"\x1b[?1049l"] {
            terminal.advance(step);
        }
        assert!(terminal.rows_above(1).is_none(), "after the other screen");
        // Cleared, then made narrower: the rows move, still cleared.
        let mut terminal = Terminal::new(TerminalSize::new(10, 40));
        terminal.advance(format!("{}\r\n", "s".repeat(39)).repeat(100).as_bytes());
        terminal.advance(b"\x1b[H\x1b[2J");
        terminal.resize(TerminalSize::new(10, 20));
        assert!(terminal.rows_above(1).is_none(), "after a reflow");
        // Also when the other screen was shown at the time.
        let mut terminal = Terminal::new(TerminalSize::new(10, 40));
        terminal.advance(format!("{}\r\n", "s".repeat(39)).repeat(100).as_bytes());
        terminal.advance(b"\x1b[H\x1b[2J\x1b[?1049h");
        terminal.resize(TerminalSize::new(10, 20));
        terminal.advance(b"\x1b[?1049l");
        assert!(terminal.rows_above(1).is_none(), "after a hidden reflow");
    }

    /// Cells the emulator was made to write or move by `output`, about.
    fn work(output: &str) -> usize {
        work_in(output, 512)
    }

    /// As `work`, with output read `piece` bytes at a time.
    fn work_in(output: &str, piece: usize) -> usize {
        let mut terminal = Terminal::new(TerminalSize::new(50, 200));
        let before = crate::guard::WORK.with(std::cell::Cell::get);
        // As it is read: each piece may bring room.
        for piece in output.as_bytes().chunks(piece) {
            terminal.advance(piece);
        }
        crate::guard::WORK.with(std::cell::Cell::get) - before
    }

    #[test]
    fn no_output_makes_the_emulator_work_without_limit() {
        // What cuts output into pieces, writes over a cell or moves the row
        // must not give more room to repeat.
        let per_byte = |unit: &str| {
            let output = unit.repeat(8 * 1024 / unit.len());
            // Less what a whole screen may be drawn with at first.
            work(&output).saturating_sub(most_room(50 * 200)) / output.len()
        };
        for unit in [
            "a\x1b[65535b",
            "a\x1b[65535b\x1b[3J",
            "a\x1b[65535b\x1bc",
            "\x1b[4ha\x1b[65535b\x1b[3J",
            "\x1b[4ha\x1b[65535b",
            "a\u{301}\x1b[65535b\x1b[3J",
            "a\x1b[65535bb\x1b[9999b",
            "a\x1b[200b\x1b]133;A\x07",
            "a\x1b[065535b",
            "a\x1b[65535;1b",
            "a\x1b[6\n5535b",
            "a\x1b[65535:1b",
        ] {
            let cost = per_byte(unit);
            assert!(cost < 3_000, "{unit:?} costs {cost} cells for each byte");
        }
        // Repetitions with no character between them: a run goes on from
        // one piece to the next, also from one that was shortened.
        // In insert mode a printed character moves the rest of its row:
        // about a row for each byte, as plain text costs, besides the room.
        for unit in [
            "\x1b[H\x1b[65b",
            "\x1b[H\x1b[64b",
            "\x1b[3J\x1b[64b",
            "\x1b[65535;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;b",
            "\x1b[H\u{301}\x1b[64b",
            "\x1b[Ha\x1b[64b",
            "\x1b[H\x1b[2J\x1b[64b",
        ] {
            let output = format!("\x1b[4ha{}", unit.repeat(8 * 1024 / unit.len()));
            for piece in [512, 13, 7, 1] {
                let cost =
                    work_in(&output, piece).saturating_sub(most_room(50 * 200)) / output.len();
                assert!(
                    cost <= 200 + 2 * REPEAT_PER_BYTE,
                    "{unit:?} in pieces of {piece} costs {cost} cells for each byte"
                );
            }
        }
        // As programs draw with it.
        let mut terminal = Terminal::new(TerminalSize::new(50, 200));
        for _ in 0..40 {
            terminal.advance("\x1b[H".as_bytes());
            for row in 1..=50 {
                let line = format!("\x1b[{row};1H\x1b[3{}m=\x1b[199b", row % 8);
                terminal.advance(line.as_bytes());
            }
            let text = terminal.screen_text();
            assert_eq!(text.matches('=').count(), 50 * 200);
            terminal.advance(b"\x1b[2J");
        }
    }

    #[test]
    fn what_ends_a_sequence_is_filtered_too() {
        // One that is too long is cut short, and a mark ends what is open:
        // the emulator takes what it has as it was.
        let long = "x".repeat(70 * 1024);
        let mark = "\x1b]133;A\x07";
        for end in [long.as_str(), mark, "\x18", "\x1b[0m"] {
            let mut terminal = Terminal::new(TerminalSize::new(3, 20));
            let url = format!("\x1b]8;;http://{}{end}", "u".repeat(3_000));
            terminal.advance(url.as_bytes());
            terminal.advance(b"\x1b\\\x1b[Hlink");
            let row = &terminal.term.grid()[Line(0)];
            let linked = (0..4).any(|column| row[Column(column)].hyperlink().is_some());
            assert!(!linked, "after {} bytes", end.len());
            let mut terminal = Terminal::new(TerminalSize::new(3, 20));
            let title = format!("\x1b]2;{}{end}", "t".repeat(3_000));
            terminal.advance(title.as_bytes());
            terminal.advance(b"\x1b\\\x1b[22t");
            assert!(
                longest_title() <= MAX_TITLE_CHARS,
                "after {} bytes",
                end.len()
            );
        }
    }

    /// The longest title the emulator was given, in this thread.
    fn longest_title() -> usize {
        crate::guard::TITLE.with(std::cell::Cell::get)
    }

    #[test]
    fn a_drag_from_a_summary_survives_a_history_made_shorter() {
        let terminal = folded();
        let shown = terminal.screen_text_shown();
        let fold = shown.lines().position(|line| line.contains("hidden"));
        let fold = fold.expect("a summary");
        for change in ["\x1b[3J", "\x1b[?1049h"] {
            let mut terminal = folded();
            terminal.start_selection(SelectionKind::Simple, SelectionPoint::new(fold, 3));
            terminal.advance(change.as_bytes());
            let selected = terminal.selection_text();
            terminal.extend_selection(SelectionPoint::new(0, 9));
            if selected.is_none() {
                assert_eq!(terminal.selection_text(), None, "{change:?}");
            }
        }
        // The oldest lines were forgotten: it still starts where it did.
        let mut terminal = Terminal::new(TerminalSize::new(12, 20));
        terminal.advance("old\r\n".repeat(1_000).as_bytes());
        for (name, lines) in [("one", "a\r\n"), ("two", "b1\r\nb2\r\nb3\r\n")] {
            let run = format!(
                "{}{name}\r\n\x1b]133;C\x07{lines}\x1b]133;D;0\x07",
                "\x1b]133;A\x07$ \x1b]133;B\x07"
            );
            terminal.advance(run.as_bytes());
        }
        let id = terminal.blocks()[1].id();
        terminal.toggle_collapsed(id);
        let shown = terminal.screen_text_shown();
        let fold = shown
            .lines()
            .position(|line| line.contains("hidden"))
            .expect("a summary");
        terminal.start_selection(SelectionKind::Simple, SelectionPoint::new(fold, 3));
        terminal.advance("z\r\n".repeat(50).as_bytes());
        terminal.set_history_lines(500);
        assert_eq!(terminal.history_size(), 500);
        terminal.extend_selection(right(0, 0));
        let text = terminal.selection_text().expect("still there");
        assert!(
            text.starts_with("b1\nb2\nb3\nz"),
            "{:?}",
            &text[..12.min(text.len())]
        );
    }

    #[test]
    fn repetitions_do_what_the_emulator_alone_does() {
        // Each way of writing one, alone and next to others, whole and cut.
        let ways = [
            "\x1b[70b",
            "\x1b[070b",
            "\x1b[70;1b",
            "\x1b[70:2b",
            "\x1b[;70b",
            "\x1b[?70b",
            "\x1b[70 b",
            "\x1b[70$b",
            "\x1b[7\n0b",
            "\x1b[7\x7f0b",
            "\x1b[70\x18b",
            "\x1b[70\x1b[b",
            "\x1b[b",
            "\x1b[0b",
            "\x1b[200b",
            "\x1b[>80b",
            "\x1b[90\u{f1}b",
        ];
        let many = format!("\x1b[70{}b", ";1".repeat(40));
        let some = format!("\x1b[70{}b", ";1".repeat(28));
        // About as many parameters as the parser keeps.
        let edge: Vec<String> = (29..=33)
            .flat_map(|count| [";", ":1", ";1"].map(|one| format!("\x1b[70{}b", one.repeat(count))))
            .collect();
        let ways: Vec<&str> = ways
            .into_iter()
            .chain([many.as_str(), some.as_str()])
            .chain(edge.iter().map(String::as_str))
            .collect();
        let size = TerminalSize::new(6, 20);
        let text = |term: &dyn Fn(Line, Column) -> char| -> String {
            (0..6)
                .flat_map(|line| (0..20).map(move |col| (line, col)))
                .map(|(line, col)| term(Line(line), Column(col)))
                .collect()
        };
        for first in &ways {
            for second in &ways {
                for before in [
                    "a",
                    "\u{f1}",
                    "日",
                    "a\x1b]133;A\x07",
                    "\x1b[4ha",
                    "a\x1b[1m",
                    "",
                ] {
                    let output = format!("{before}{first}c{second}.");
                    let (sender, _events) = mpsc::channel();
                    let mut alone = Term::new(Config::default(), &size, EventProxy { sender });
                    let mut parser: Processor = Processor::new();
                    parser.advance(&mut alone, output.as_bytes());
                    let expected = text(&|line, col| alone.grid()[line][col].c);
                    let mut whole = Terminal::new(size);
                    whole.advance(output.as_bytes());
                    let shown = text(&|line, col| whole.term.grid()[line][col].c);
                    assert_eq!(shown, expected, "{output:?}");
                    let mut cut = Terminal::new(size);
                    for byte in output.as_bytes() {
                        cut.advance(&[*byte]);
                    }
                    let shown = text(&|line, col| cut.term.grid()[line][col].c);
                    assert_eq!(shown, expected, "{output:?}, byte by byte");
                }
            }
        }
    }

    #[test]
    fn output_reaches_the_emulator_in_one_place() {
        let source = include_str!("terminal.rs");
        let code = source.split("mod tests {").next().expect("the code");
        for call in ["parser.advance(", "parser.stop_sync("] {
            assert_eq!(code.matches(call).count(), 1, "{call}");
        }
    }

    #[test]
    fn programs_cannot_use_the_clipboard() {
        // OSC 52 would let any output (a file being displayed, a remote
        // host) replace what the user pastes next, or read it.
        let mut term = terminal(2, 10);
        term.advance(b"\x1b]52;c;cm0gLXJmIH4K\x07\x1b]52;c;?\x07");

        assert_eq!(term.take_events(), []);
    }

    #[test]
    fn resizes_screen() {
        let mut term = terminal(2, 10);
        term.resize(TerminalSize::new(4, 20));

        assert_eq!(term.size(), TerminalSize::new(4, 20));
        assert_eq!(term.screen_lines().len(), 4);
    }

    fn right(row: usize, col: usize) -> SelectionPoint {
        SelectionPoint {
            right_half: true,
            ..SelectionPoint::new(row, col)
        }
    }

    #[test]
    fn selects_text_across_rows() {
        let mut term = terminal(3, 20);
        term.advance(b"hello world\r\nsecond line");

        term.start_selection(SelectionKind::Simple, SelectionPoint::new(0, 6));
        term.extend_selection(right(1, 5));

        assert_eq!(term.selection_text().as_deref(), Some("world\nsecond"));
    }

    #[test]
    fn a_click_without_drag_selects_nothing() {
        let mut term = terminal(2, 20);
        term.advance(b"hello");

        term.start_selection(SelectionKind::Simple, SelectionPoint::new(0, 2));
        assert_eq!(term.selection_text(), None);

        term.start_selection(SelectionKind::Simple, SelectionPoint::new(0, 0));
        term.extend_selection(right(0, 1));
        term.clear_selection();
        assert_eq!(term.selection_text(), None);
    }

    #[test]
    fn selects_words_and_lines() {
        let mut term = terminal(2, 30);
        term.advance(b"cargo build --release\r\nnext");

        term.start_selection(SelectionKind::Word, SelectionPoint::new(0, 7));
        assert_eq!(term.selection_text().as_deref(), Some("build"));

        term.start_selection(SelectionKind::Line, SelectionPoint::new(0, 3));
        assert_eq!(
            term.selection_text().as_deref(),
            Some("cargo build --release\n")
        );
    }

    #[test]
    fn selection_follows_the_scroll_position() {
        let mut term = terminal(2, 10);
        term.advance(b"one\r\ntwo\r\nthree");
        term.scroll(1);

        term.start_selection(SelectionKind::Line, SelectionPoint::new(0, 0));
        assert_eq!(term.selection_text().as_deref(), Some("one\n"));
    }

    /// The emulator's parser can skip up to two bytes (including an ESC)
    /// after a character split between two reads, so the result must not
    /// depend on where reads end.
    #[test]
    fn characters_split_between_reads_are_joined() {
        for (first, second) in [
            (&b"e\xcc"[..], &b"\x81\x1b\x800"[..]),
            // An invalid sequence before the cut character.
            (&b"e\xcc\xcc"[..], &b"\x81\x1b\x800"[..]),
            (&b"e\xe6\x97\xcc"[..], &b"\x81\x1b]133;A\x07x"[..]),
            (&b"\xf0\x9f\x98\xf0\x9f"[..], &b"\x98\x80\x1b[31mz"[..]),
            (&b"\xce"[..], &b"\x99)\xb5"[..]),
            (&b"x\xe6\x97"[..], &b"\xa5\x1b\xe6\x97\xa5"[..]),
        ] {
            let mut whole = terminal(2, 20);
            whole.advance(&[first, second].concat());
            let mut split = terminal(2, 20);
            split.advance(first);
            split.advance(second);

            assert_eq!(split.screen(), whole.screen(), "{first:?} | {second:?}");
        }
    }

    /// An OSC cut off at its limit with a multi-byte character at the cut,
    /// followed by marks: the result is the same wherever the reads end.
    #[test]
    fn a_cut_off_sequence_is_independent_of_reads() {
        use crate::marks::MAX_OSC_BYTES;

        for shift in 0..4 {
            let mut bytes =
                format!("\x1b]0;{}", "x".repeat(MAX_OSC_BYTES - 4 - shift)).into_bytes();
            bytes.extend("日本語".as_bytes());
            bytes.extend(b"\r\n\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07");
            let mut whole = terminal(4, 20);
            whole.advance(&bytes);
            let expected = (whole.screen(), whole.blocks().len());

            let near_cut = MAX_OSC_BYTES - 8..MAX_OSC_BYTES + 8;
            let near_marks = bytes.len() - 40..bytes.len();
            for split in near_cut.chain(near_marks) {
                let mut term = terminal(4, 20);
                term.advance(&bytes[..split]);
                term.advance(&bytes[split..]);
                assert_eq!(
                    (term.screen(), term.blocks().len()),
                    expected,
                    "shift {shift}, split {split}"
                );
            }
        }
    }

    #[test]
    fn utf8_suffixes() {
        assert_eq!(incomplete_utf8_suffix(b"abc"), 0);
        assert_eq!(incomplete_utf8_suffix(b"a\xe6\x97"), 2);
        assert_eq!(incomplete_utf8_suffix(b"a\xe6\x97\xa5"), 0);
        assert_eq!(incomplete_utf8_suffix(b"\xf0\x9f\x98"), 3);
        assert_eq!(incomplete_utf8_suffix(b"\xcc"), 1);
        assert_eq!(incomplete_utf8_suffix(b"\x80\x80"), 0);
        assert_eq!(incomplete_utf8_suffix(b""), 0);
    }

    /// Output arriving while the view is scrolled back could leave the
    /// emulator's view offset larger than its history, so drawing read rows
    /// that do not exist (a panic in debug builds, wrong rows in release).
    #[test]
    fn the_view_never_scrolls_past_the_history() {
        let mut term = terminal(3, 2);
        term.advance(b"\x1b[2;4r\x1b[2J");
        term.scroll(1);
        term.advance("日本   ".as_bytes());

        assert!(term.scroll_offset() <= term.history_size());
        let _ = term.screen();
    }

    /// A wide character needs two columns; with one, the emulator panicked.
    /// A window shrunk to its minimum produced exactly that grid.
    #[test]
    fn wide_characters_in_the_narrowest_terminal() {
        let narrow = TerminalSize { rows: 1, cols: 1 };
        let mut term = Terminal::new(narrow);
        term.advance("日本".as_bytes());

        let mut term = terminal(3, 10);
        term.resize(narrow);
        term.advance("日本".as_bytes());
        assert_eq!(term.size().cols, MIN_COLUMNS);
    }

    #[test]
    fn size_is_never_zero() {
        assert_eq!(TerminalSize::new(0, 0), TerminalSize { rows: 1, cols: 2 });
    }
}
