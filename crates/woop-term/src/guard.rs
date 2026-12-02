//! What output may make the emulator store and do, bounded as its own
//! parser understands it (ADR 0051): everything passes on as it is, but the
//! characters that would pile up.

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::cursor_icon::CursorIcon;
use alacritty_terminal::vte::ansi::{
    Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, Hyperlink, KeyboardModes,
    KeyboardModesApplyBehavior, LineClearMode, Mode, ModifyOtherKeys, PrivateMode, Rgb,
    ScpCharPath, ScpUpdateMode, StandardCharset, TabulationClearMode,
};

use crate::screen::MAX_COMBINING;
use crate::terminal::sanitize_title;

/// Times a character may follow itself once the output asked for more
/// characters than it can show.
pub(crate) const MAX_RUN: usize = 64;

/// What repeating a mark costs, in cells.
const MARK_COST: usize = 8;

/// Whether `c` may take no cell of its own. The letters of most text surely
/// do, so the cell is not looked at for them.
#[inline]
fn may_be_mark(c: char) -> bool {
    !matches!(c, '\0'..='\u{ac}' | '\u{ae}'..='\u{2ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}')
}

#[cfg(test)]
thread_local! {
    /// Cells written or moved, about, and times asked to: for tests.
    pub(crate) static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The longest title given to the emulator.
    pub(crate) static TITLE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Passes one piece of output to the emulator.
pub(crate) struct Guard<'a, T> {
    term: &'a mut Term<T>,
    /// What output may still cost by repeating characters, in cells: more
    /// only comes with the bytes that are received.
    /// Characters that may be the text of this piece, one for each byte:
    /// text is never dropped, however much there is of it.
    text: usize,
    room: &'a mut usize,
    last: char,
    /// How long the history was when the whole main screen was last
    /// cleared.
    pub(crate) cleared: Option<usize>,
    run: usize,
}

impl<'a, T: EventListener> Guard<'a, T> {
    /// For a piece of `length` bytes.
    /// `streak` is the last character and how many times it came in a
    /// row, before this piece: a run goes on across pieces.
    pub(crate) fn new(
        term: &'a mut Term<T>,
        length: usize,
        room: &'a mut usize,
        streak: (char, usize),
    ) -> Self {
        Self {
            term,
            text: length,
            room,
            last: streak.0,
            cleared: None,
            run: streak.1,
        }
    }

    /// The last character, and how many times it came in a row.
    pub(crate) fn streak(&self) -> (char, usize) {
        (self.last, self.run)
    }

    /// More tabs than this lead nowhere else.
    fn at_most_a_row(&self, count: u16) -> u16 {
        count.min(u16::try_from(self.term.columns()).unwrap_or(u16::MAX))
    }

    /// The last character comes again: whether it may. Text and `CSI b` are
    /// told apart only by how much there is: a few bytes repeat a character
    /// tens of thousands of times.
    #[cold]
    #[inline(never)]
    fn repeats(&mut self) -> bool {
        self.run += 1;
        if self.text > 0 {
            self.text -= 1;
            return true;
        }
        if *self.room == 0 && self.run > MAX_RUN {
            return false;
        }
        // Inserting moves the rest of the row.
        let cost = if self.term.mode().contains(TermMode::INSERT) {
            let column = self.term.grid().cursor.point.column.0;
            self.term.columns().saturating_sub(column).max(1)
        } else if may_be_mark(self.last) {
            MARK_COST
        } else {
            1
        };
        *self.room = self.room.saturating_sub(cost);
        true
    }

    /// A character that may be a mark over another: the cell it would go to
    /// keeps a bounded number of them. The cell is found as the emulator
    /// does.
    #[inline(never)]
    fn input_mark(&mut self, c: char) {
        let cursor = &self.term.grid().cursor;
        let line = cursor.point.line;
        let mut column = cursor.point.column;
        if !cursor.input_needs_wrap {
            column.0 = column.saturating_sub(1);
        }
        let row = &self.term.grid()[line];
        if row[column].flags.contains(Flags::WIDE_CHAR_SPACER) {
            column.0 = column.saturating_sub(1);
        }
        let cell = &row[column];
        let count = |marks: Option<&[char]>| marks.map_or(0, <[char]>::len);
        if count(cell.zerowidth()) < MAX_COMBINING {
            return Handler::input(self.term, c);
        }
        // Full. Only the emulator knows whether it is a mark: if it was
        // added, the cell is put back as it was.
        let full = cell.extra.clone();
        Handler::input(self.term, c);
        let cell = &mut self.term.grid_mut()[line][column];
        if count(cell.zerowidth()) > MAX_COMBINING {
            cell.extra = full;
        }
    }
}

impl<T: EventListener> Handler for Guard<'_, T> {
    #[inline]
    fn input(&mut self, c: char) {
        if c == self.last {
            if !self.repeats() {
                // The parser went over it all the same.
                #[cfg(test)]
                WORK.with(|work| work.set(work.get() + 1));
                return;
            }
        } else {
            self.last = c;
            self.run = 1;
        }
        #[cfg(test)]
        {
            let inserts = self.term.mode().contains(TermMode::INSERT);
            let column = self.term.grid().cursor.point.column.0;
            let moved = self.term.columns().saturating_sub(column);
            let cells = if inserts { moved } else { 1 };
            WORK.with(|work| work.set(work.get() + cells));
        }
        if may_be_mark(c) {
            self.input_mark(c);
        } else {
            Handler::input(self.term, c);
        }
    }

    fn set_title(&mut self, a0: Option<String>) {
        // Titles can be put aside thousands of times, each whole.
        let title = a0.map(|title| sanitize_title(&title));
        #[cfg(test)]
        if let Some(title) = &title {
            TITLE.with(|longest| longest.set(longest.get().max(title.chars().count())));
        }
        Handler::set_title(self.term, title);
    }

    fn set_cursor_style(&mut self, a0: Option<CursorStyle>) {
        Handler::set_cursor_style(self.term, a0);
    }

    fn set_cursor_shape(&mut self, a0: CursorShape) {
        Handler::set_cursor_shape(self.term, a0);
    }

    fn goto(&mut self, a0: i32, a1: usize) {
        Handler::goto(self.term, a0, a1);
    }

    fn goto_line(&mut self, a0: i32) {
        Handler::goto_line(self.term, a0);
    }

    fn goto_col(&mut self, a0: usize) {
        Handler::goto_col(self.term, a0);
    }

    fn insert_blank(&mut self, a0: usize) {
        Handler::insert_blank(self.term, a0);
    }

    fn move_up(&mut self, a0: usize) {
        Handler::move_up(self.term, a0);
    }

    fn move_down(&mut self, a0: usize) {
        Handler::move_down(self.term, a0);
    }

    fn identify_terminal(&mut self, a0: Option<char>) {
        Handler::identify_terminal(self.term, a0);
    }

    fn device_status(&mut self, a0: usize) {
        Handler::device_status(self.term, a0);
    }

    fn move_forward(&mut self, a0: usize) {
        Handler::move_forward(self.term, a0);
    }

    fn move_backward(&mut self, a0: usize) {
        Handler::move_backward(self.term, a0);
    }

    fn move_down_and_cr(&mut self, a0: usize) {
        Handler::move_down_and_cr(self.term, a0);
    }

    fn move_up_and_cr(&mut self, a0: usize) {
        Handler::move_up_and_cr(self.term, a0);
    }

    fn put_tab(&mut self, a0: u16) {
        Handler::put_tab(self.term, self.at_most_a_row(a0));
    }

    fn backspace(&mut self) {
        Handler::backspace(self.term);
    }

    fn carriage_return(&mut self) {
        Handler::carriage_return(self.term);
    }

    fn linefeed(&mut self) {
        Handler::linefeed(self.term);
    }

    fn bell(&mut self) {
        Handler::bell(self.term);
    }

    fn substitute(&mut self) {
        Handler::substitute(self.term);
    }

    fn newline(&mut self) {
        Handler::newline(self.term);
    }

    fn set_horizontal_tabstop(&mut self) {
        Handler::set_horizontal_tabstop(self.term);
    }

    fn scroll_up(&mut self, a0: usize) {
        Handler::scroll_up(self.term, a0);
    }

    fn scroll_down(&mut self, a0: usize) {
        Handler::scroll_down(self.term, a0);
    }

    fn insert_blank_lines(&mut self, a0: usize) {
        Handler::insert_blank_lines(self.term, a0);
    }

    fn delete_lines(&mut self, a0: usize) {
        Handler::delete_lines(self.term, a0);
    }

    fn erase_chars(&mut self, a0: usize) {
        Handler::erase_chars(self.term, a0);
    }

    fn delete_chars(&mut self, a0: usize) {
        Handler::delete_chars(self.term, a0);
    }

    fn move_backward_tabs(&mut self, a0: u16) {
        // Without stops it would go over the row again for each.
        Handler::move_backward_tabs(self.term, self.at_most_a_row(a0));
    }

    fn move_forward_tabs(&mut self, a0: u16) {
        Handler::move_forward_tabs(self.term, self.at_most_a_row(a0));
    }

    fn save_cursor_position(&mut self) {
        Handler::save_cursor_position(self.term);
    }

    fn restore_cursor_position(&mut self) {
        Handler::restore_cursor_position(self.term);
    }

    fn clear_line(&mut self, a0: LineClearMode) {
        Handler::clear_line(self.term, a0);
    }

    fn clear_screen(&mut self, a0: ClearMode) {
        // From the first cell down is all of it.
        let first = self.term.grid().cursor.point;
        let whole = match a0 {
            ClearMode::All => true,
            ClearMode::Below => first.line.0 == 0 && first.column.0 == 0,
            _ => false,
        };
        Handler::clear_screen(self.term, a0);
        // The alternate screen has no history above it.
        if whole && !self.term.mode().contains(TermMode::ALT_SCREEN) {
            self.cleared = Some(self.term.grid().history_size());
        }
    }

    fn clear_tabs(&mut self, a0: TabulationClearMode) {
        Handler::clear_tabs(self.term, a0);
    }

    fn set_tabs(&mut self, a0: u16) {
        Handler::set_tabs(self.term, a0);
    }

    fn reset_state(&mut self) {
        Handler::reset_state(self.term);
    }

    fn reverse_index(&mut self) {
        Handler::reverse_index(self.term);
    }

    fn terminal_attribute(&mut self, a0: Attr) {
        Handler::terminal_attribute(self.term, a0);
    }

    fn set_mode(&mut self, a0: Mode) {
        Handler::set_mode(self.term, a0);
    }

    fn unset_mode(&mut self, a0: Mode) {
        Handler::unset_mode(self.term, a0);
    }

    fn report_mode(&mut self, a0: Mode) {
        Handler::report_mode(self.term, a0);
    }

    fn set_private_mode(&mut self, a0: PrivateMode) {
        Handler::set_private_mode(self.term, a0);
    }

    fn unset_private_mode(&mut self, a0: PrivateMode) {
        Handler::unset_private_mode(self.term, a0);
    }

    fn report_private_mode(&mut self, a0: PrivateMode) {
        Handler::report_private_mode(self.term, a0);
    }

    fn set_scrolling_region(&mut self, a0: usize, a1: Option<usize>) {
        Handler::set_scrolling_region(self.term, a0, a1);
    }

    fn set_keypad_application_mode(&mut self) {
        Handler::set_keypad_application_mode(self.term);
    }

    fn unset_keypad_application_mode(&mut self) {
        Handler::unset_keypad_application_mode(self.term);
    }

    fn set_active_charset(&mut self, a0: CharsetIndex) {
        Handler::set_active_charset(self.term, a0);
    }

    fn configure_charset(&mut self, a0: CharsetIndex, a1: StandardCharset) {
        Handler::configure_charset(self.term, a0, a1);
    }

    fn set_color(&mut self, a0: usize, a1: Rgb) {
        Handler::set_color(self.term, a0, a1);
    }

    fn dynamic_color_sequence(&mut self, a0: String, a1: usize, a2: &str) {
        Handler::dynamic_color_sequence(self.term, a0, a1, a2);
    }

    fn reset_color(&mut self, a0: usize) {
        Handler::reset_color(self.term, a0);
    }

    fn clipboard_store(&mut self, a0: u8, a1: &[u8]) {
        Handler::clipboard_store(self.term, a0, a1);
    }

    fn clipboard_load(&mut self, a0: u8, a1: &str) {
        Handler::clipboard_load(self.term, a0, a1);
    }

    fn decaln(&mut self) {
        Handler::decaln(self.term);
    }

    fn push_title(&mut self) {
        Handler::push_title(self.term);
    }

    fn pop_title(&mut self) {
        Handler::pop_title(self.term);
    }

    fn text_area_size_pixels(&mut self) {
        Handler::text_area_size_pixels(self.term);
    }

    fn text_area_size_chars(&mut self) {
        Handler::text_area_size_chars(self.term);
    }

    /// Each cell would keep its link, and Woop uses none.
    fn set_hyperlink(&mut self, _: Option<Hyperlink>) {}

    fn set_mouse_cursor_icon(&mut self, a0: CursorIcon) {
        Handler::set_mouse_cursor_icon(self.term, a0);
    }

    fn report_keyboard_mode(&mut self) {
        Handler::report_keyboard_mode(self.term);
    }

    fn push_keyboard_mode(&mut self, a0: KeyboardModes) {
        Handler::push_keyboard_mode(self.term, a0);
    }

    fn pop_keyboard_modes(&mut self, a0: u16) {
        Handler::pop_keyboard_modes(self.term, a0);
    }

    fn set_keyboard_mode(&mut self, a0: KeyboardModes, a1: KeyboardModesApplyBehavior) {
        Handler::set_keyboard_mode(self.term, a0, a1);
    }

    fn set_modify_other_keys(&mut self, a0: ModifyOtherKeys) {
        Handler::set_modify_other_keys(self.term, a0);
    }

    fn report_modify_other_keys(&mut self) {
        Handler::report_modify_other_keys(self.term);
    }

    fn set_scp(&mut self, a0: ScpCharPath, a1: ScpUpdateMode) {
        Handler::set_scp(self.term, a0, a1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::term::Config;

    struct Size;

    impl Dimensions for Size {
        fn total_lines(&self) -> usize {
            4
        }
        fn screen_lines(&self) -> usize {
            4
        }
        fn columns(&self) -> usize {
            8
        }
    }

    #[test]
    fn what_is_taken_for_a_letter_is_never_a_mark() {
        let letters = ('\u{20}'..='\u{ffff}').filter(|&c| !may_be_mark(c));
        for c in letters.filter(|c| !c.is_control()) {
            let mut term = Term::new(Config::default(), &Size, VoidListener);
            term.input('a');
            term.input(c);
            let marks = term.grid()[alacritty_terminal::index::Line(0)]
                [alacritty_terminal::index::Column(0)]
            .zerowidth();
            assert_eq!(marks, None, "{:x}", u32::from(c));
        }
    }

    #[test]
    fn the_emulator_is_given_titles_already_cut() {
        use alacritty_terminal::event::Event;
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct Titles(Arc<Mutex<Vec<usize>>>);

        impl EventListener for Titles {
            fn send_event(&self, event: Event) {
                if let Event::Title(title) = event {
                    self.0.lock().expect("lock").push(title.chars().count());
                }
            }
        }

        let titles = Titles::default();
        let mut term = Term::new(Config::default(), &Size, titles.clone());
        let mut room = 0;
        let mut guard = Guard::new(&mut term, 1, &mut room, (char::default(), 0));
        guard.set_title(Some("t".repeat(60_000)));
        guard.push_title();
        guard.set_title(Some("short".into()));
        guard.pop_title();
        assert_eq!(*titles.0.lock().expect("lock"), [256, 5, 256]);
    }
}
