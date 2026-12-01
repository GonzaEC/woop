//! Bounds the time spent shaping symbols with fallback fonts (ADR 0034).
//!
//! The first time a character is shaped with fallback fonts, every
//! installed font may be tried, and one cell may hold several characters.
//! Output decides what is on the screen, so without a limit one screen
//! freezes the window for seconds. Symbols are therefore tried here first,
//! timed, and drawn with fallback fonts only if a font has them and there
//! is time left.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use iced::Font;
use iced::advanced::graphics::text::{self, cosmic_text};
use woop_term::{Cell, Screen};

/// How often symbols that wait are looked at again.
pub const INTERVAL: Duration = Duration::from_millis(50);

/// Most time spent shaping in a burst, in milliseconds.
const BURST: f64 = 16.0;

/// Milliseconds of shaping regained per millisecond.
const REFILL: f64 = 0.25;

/// A symbol that takes no longer than this is ordinary.
const ORDINARY: f64 = 0.02;

/// Ordinary symbols already tried that a screen may add at once, whatever
/// time is left: typing and spinners never wait for another pane.
const FREE: usize = 256;

/// Most time, in milliseconds, that shaping all symbols of a screen may
/// take: it is spent again at once if the window's text cache is lost.
const MAX_SCREEN: f64 = 50.0;

/// Most symbols remembered.
const MAX_KNOWN: usize = 65_536;

/// Longest session name, in characters.
const MAX_NAME: usize = 32;

/// Longest text of a card, in characters.
const MAX_TEXT: usize = 64;

/// Most milliseconds a character of a name, and a whole name, may take.
const NAME_CHARACTER: f64 = 0.5;
const NAME: f64 = 1.0;

/// Set in the keys of cells with combining marks, and of names.
const MARKED: u64 = 1 << 63;
const NAMED: u64 = 1 << 62;
const LETTER: u64 = 1 << 61;

/// Hashes with a secret of this process, so output cannot make keys meet.
static HASHER: LazyLock<RandomState> = LazyLock::new(RandomState::new);

/// What is known of a symbol: the milliseconds it takes to shape, or `None`
/// if no font has it.
type Cost = Option<f64>;

/// The symbols tried so far, and the time left to try more. There is one
/// for the whole window, whose panes share its thread and its fonts.
#[derive(Debug)]
struct Budget {
    known: HashMap<u64, Cost>,
    left: f64,
    updated: Option<Instant>,
}

thread_local! {
    static BUDGET: RefCell<Budget> = RefCell::new(Budget::new());
}

impl Budget {
    fn new() -> Self {
        Self {
            known: HashMap::new(),
            left: BURST,
            updated: None,
        }
    }

    /// Counts the time that passed until `now`.
    fn refill(&mut self, now: Instant) {
        if let Some(updated) = self.updated {
            let passed = now.saturating_duration_since(updated).as_secs_f64() * 1_000.0;
            self.left = (self.left + passed * REFILL).min(BURST);
        }
        self.updated = Some(now);
    }

    /// Takes time from what is left. What is owed is bounded, so nobody
    /// waits long once the output that spent it stops.
    fn spend(&mut self, time: f64) {
        self.left = (self.left - time).max(-BURST);
    }

    /// The cost of a symbol, trying it if there is time left. `None` if it
    /// has to wait.
    fn cost(&mut self, key: u64, try_it: impl FnOnce() -> (Cost, f64)) -> Option<Cost> {
        if let Some(&cost) = self.known.get(&key) {
            return Some(cost);
        }
        if self.left <= 0.0 {
            return None;
        }
        let (cost, spent) = try_it();
        self.spend(spent);
        if self.known.len() >= MAX_KNOWN {
            self.known.clear();
        }
        self.known.insert(key, cost);
        Some(cost)
    }
}

/// Shapes `content` as the drawing would, and returns what it costs and the
/// milliseconds this took.
fn try_symbol(content: &str, font: Font) -> (Cost, f64) {
    let Ok(mut fonts) = text::font_system().write() else {
        return (None, 0.0);
    };
    let fonts = fonts.raw();
    let mut shape = || {
        let start = Instant::now();
        let mut buffer = cosmic_text::Buffer::new(fonts, cosmic_text::Metrics::new(14.0, 18.0));
        buffer.set_text(
            fonts,
            content,
            &text::to_attributes(font),
            cosmic_text::Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(fonts, false);
        let found = buffer
            .layout_runs()
            .all(|run| run.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
        (found, start.elapsed().as_secs_f64() * 1_000.0)
    };
    let (found, mut spent) = shape();
    let mut cost = spent;
    // The first time may have loaded fonts: what counts is the next ones.
    if found && cost > ORDINARY {
        cost = shape().1;
        spent += cost;
    }
    (found.then_some(cost), spent)
}

/// The symbols of a pane's screen that may be shaped with fallback fonts.
#[derive(Debug, Default)]
pub struct Glyphs {
    /// With what each takes to shape.
    allowed: HashMap<u64, f64>,
    pending: bool,
}

/// What the text cache tells apart: the characters and the font's variant.
/// Without combining marks, as nearly always, no hashing is needed.
fn key(cell: &Cell) -> u64 {
    let simple = u64::from(u32::from(cell.ch))
        | u64::from(cell.style.bold) << 32
        | u64::from(cell.style.italic) << 33;
    if cell.combining.is_empty() {
        return simple;
    }
    HASHER.hash_one((simple, &cell.combining)) | MARKED
}

/// Whether drawing `cell` may need a fallback font: cells of ASCII are
/// drawn in runs with the main font, and block elements as shapes (ADR
/// 0032).
fn is_symbol(cell: &Cell) -> bool {
    !cell.ch.is_ascii() && !matches!(cell.ch, '\u{2580}'..='\u{259f}')
}

/// `font` in the variant `cell` is drawn with.
pub fn variant(mut font: Font, cell: &Cell) -> Font {
    if cell.style.bold {
        font.weight = iced::font::Weight::Bold;
    }
    if cell.style.italic {
        font.style = iced::font::Style::Italic;
    }
    font
}

impl Glyphs {
    /// Takes a new screen, or the time that passed on the same one, into
    /// account. Symbols no longer shown are forgotten, as the text cache
    /// forgets them, and new ones are allowed while there is time. Returns
    /// whether any was.
    pub fn step(&mut self, screen: &Screen, font: Font) -> bool {
        BUDGET.with_borrow_mut(|budget| {
            self.step_with(screen, budget, Instant::now(), |cell| {
                let mut content = String::with_capacity(8);
                content.push(cell.ch);
                content.extend(&cell.combining);
                try_symbol(&content, variant(font, cell))
            })
        })
    }

    fn step_with(
        &mut self,
        screen: &Screen,
        budget: &mut Budget,
        now: Instant,
        mut try_it: impl FnMut(&Cell) -> (Cost, f64),
    ) -> bool {
        budget.refill(now);
        let mut kept = HashMap::new();
        let mut granted = false;
        let mut free = FREE;
        let mut total = 0.0;
        self.pending = false;
        // Screens repeat few symbols: those just seen need no lookups. A
        // key is never 0.
        let mut recent = [0; 256];
        for cell in screen.cells.iter().filter(|cell| is_symbol(cell)) {
            let key = key(cell);
            let slot = (key % 256) as usize;
            if recent[slot] == key {
                continue;
            }
            recent[slot] = key;
            if kept.contains_key(&key) {
                continue;
            }
            // A symbol shown stays, even if the budget forgot it.
            let shown = self.allowed.get(&key).copied();
            let cost = match shown
                .map(Some)
                .or_else(|| budget.cost(key, || try_it(cell)))
            {
                Some(Some(cost)) => cost,
                Some(None) => continue,
                None => {
                    self.pending = true;
                    continue;
                }
            };
            if total + cost > MAX_SCREEN {
                continue;
            }
            // What was tried is paid for; drawing it shapes it once more.
            if shown.is_none() {
                if cost <= ORDINARY && free > 0 {
                    free -= 1;
                } else if budget.left <= 0.0 {
                    self.pending = true;
                    continue;
                }
                budget.spend(cost);
                granted = true;
            }
            total += cost;
            kept.insert(key, cost);
        }
        self.allowed = kept;
        granted
    }

    /// Whether symbols wait for their turn.
    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Whether `cell` may be shaped with fallback fonts.
    pub fn allows(&self, cell: &Cell) -> bool {
        self.allowed.contains_key(&key(cell))
    }

    /// Forgets the screen's symbols: the font changed.
    pub fn clear(&mut self) {
        self.allowed.clear();
    }
}

/// Forgets every symbol tried: the font changed, so all are tried again.
pub fn forget() {
    BUDGET.with_borrow_mut(|budget| budget.known.clear());
}

/// A session's name as it may be drawn. Programs choose it, so it is cut,
/// and the characters no font has, or that take long, are replaced: all of
/// them if it takes long as a whole, as marks no font has with their base.
pub fn drawable_name(name: &str, font: Font) -> String {
    drawable(name, MAX_NAME, font)
}

/// The text of a notice, as [`drawable_name`] does with names.
pub fn drawable_text(text: &str, font: Font) -> String {
    drawable(text, MAX_TEXT, font)
}

/// Longest notice, in characters.
const MAX_NOTICE: usize = 300;

/// A line that may quote what is not Woop's (a file, the name of a program),
/// as [`drawable_name`] does with names.
pub fn drawable_line(text: &str, font: Font) -> String {
    let line = text.replace(['\r', '\n'], "  ");
    drawable(&line, MAX_NOTICE, font)
}

fn drawable(text: &str, max: usize, font: Font) -> String {
    BUDGET.with_borrow_mut(|budget| {
        drawable_with(text, max, budget, Instant::now(), |text| {
            try_symbol(text, font)
        })
    })
}

fn drawable_with(
    name: &str,
    max: usize,
    budget: &mut Budget,
    now: Instant,
    mut try_it: impl FnMut(&str) -> (Cost, f64),
) -> String {
    budget.refill(now);
    let name: String = name
        .chars()
        .filter(|&ch| !ch.is_control() && !crate::completion::is_deceptive(ch))
        .take(max)
        .map(|ch| {
            if ch.is_ascii() {
                return ch;
            }
            // Drawn with another font than the grid, so known apart.
            let key = u64::from(u32::from(ch)) | LETTER;
            match budget.cost(key, || try_it(ch.encode_utf8(&mut [0; 4]))) {
                Some(Some(cost)) if cost <= NAME_CHARACTER => ch,
                _ => '?',
            }
        })
        .collect();
    if name.is_ascii() {
        return name;
    }
    match budget.cost(HASHER.hash_one(&name) | NAMED, || try_it(&name)) {
        Some(Some(cost)) if cost <= NAME => name,
        _ => name
            .chars()
            .map(|ch| if ch.is_ascii() { ch } else { '?' })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use woop_term::{Terminal, TerminalSize};

    fn show(text: &str) -> Screen {
        let mut terminal = Terminal::new(TerminalSize::new(100, 300));
        terminal.advance(text.as_bytes());
        terminal.screen()
    }

    #[test]
    fn lines_that_quote_others_stay_one_line_and_bounded() {
        let line = drawable_line("a\r\nb\u{202e}\u{7}c", Font::MONOSPACE);
        assert_eq!(line, "a    bc");
        let long = drawable_line(&"x".repeat(5_000), Font::MONOSPACE);
        assert_eq!(long.len(), MAX_NOTICE);
    }

    #[test]
    fn names_lose_what_makes_them_read_differently() {
        let name = drawable_name("safe\u{202e}txt.\u{200b}x\u{2066}", Font::MONOSPACE);
        assert_eq!(name, "safetxt.x");
    }

    /// A screen of `count` different characters from `first`.
    fn screen(first: u32, count: u32) -> Screen {
        let text: String = (first..first + count).filter_map(char::from_u32).collect();
        show(&text)
    }

    fn allowed(glyphs: &Glyphs, screen: &Screen) -> usize {
        let cells = screen.cells.iter();
        cells.filter(|cell| glyphs.allows(cell)).count()
    }

    /// No font has it.
    fn missing(_: &Cell) -> (Cost, f64) {
        (None, 0.35)
    }

    /// A font has it, and it shapes in 2 microseconds.
    fn cheap(_: &Cell) -> (Cost, f64) {
        (Some(0.002), 0.002)
    }

    #[test]
    fn trying_unknown_symbols_takes_a_bounded_share_of_the_time() {
        let start = Instant::now();
        let mut budget = Budget::new();
        let mut panes = [Glyphs::default(), Glyphs::default(), Glyphs::default()];
        let mut spent = 0.0;
        let mut worst = 0.0f64;
        // Every millisecond, three panes get a screen of unknown symbols.
        for index in 0..200u32 {
            let now = start + Duration::from_millis(index.into());
            let before = spent;
            for (pane, glyphs) in panes.iter_mut().enumerate() {
                let screen = screen(0xf_0000 + 300 * index + 100 * pane as u32, 100);
                // Some cells hold several characters, and cost more.
                glyphs.step_with(&screen, &mut budget, now, |_| {
                    spent += 2.0;
                    (None, 2.0)
                });
            }
            worst = worst.max(spent - before);
        }
        assert!(worst <= BURST + 2.0, "{worst}");
        assert!(spent <= BURST + 200.0 * REFILL + 2.0, "{spent}");
    }

    #[test]
    fn symbols_no_font_has_are_tried_once() {
        let start = Instant::now();
        let screen = screen(0xf_0000, 10);
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        assert!(!glyphs.step_with(&screen, &mut budget, start, missing));
        assert_eq!(allowed(&glyphs, &screen), 0);
        assert!(!glyphs.pending(), "nothing to wake up for");
        glyphs.step_with(&screen, &mut budget, start, |_| panic!("tried again"));
    }

    #[test]
    fn a_screen_waiting_for_its_turn_completes_and_rests() {
        let start = Instant::now();
        let screen = screen(0xf_0000, 500);
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        glyphs.step_with(&screen, &mut budget, start, missing);
        assert!(glyphs.pending());
        for tick in 1..40 {
            glyphs.step_with(&screen, &mut budget, start + INTERVAL * tick, missing);
        }
        assert!(!glyphs.pending());
    }

    #[test]
    fn symbols_that_take_long_are_limited_per_screen_and_over_time() {
        let start = Instant::now();
        let slow = |_: &Cell| (Some(1.0), 1.0);
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        let one = screen(0xf_0000, 200);
        for tick in 0..200 {
            glyphs.step_with(&one, &mut budget, start + INTERVAL * tick, slow);
        }
        assert_eq!(allowed(&glyphs, &one), MAX_SCREEN as usize);
        assert!(!glyphs.pending());
        // Symbols that come back are drawn again, so they are paid for.
        let two = screen(0xe000, 1);
        let now = start + INTERVAL * 400;
        glyphs.step_with(&two, &mut budget, now, slow);
        glyphs.step_with(&one, &mut budget, now, slow);
        assert!(allowed(&glyphs, &one) <= BURST as usize);
        assert!(glyphs.pending());
    }

    #[test]
    fn ordinary_screens_are_complete_at_once() {
        let start = Instant::now();
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        let text = show("❯ añadió ✓ ⏵ 漢字 ─┐█ e\u{301}");
        assert!(glyphs.step_with(&text, &mut budget, start, cheap));
        assert!(!glyphs.pending());
        let complete = |glyphs: &Glyphs| {
            let mut symbols = text.cells.iter().filter(|cell| is_symbol(cell));
            symbols.all(|cell| glyphs.allows(cell))
        };
        assert!(complete(&glyphs));
        assert!(!glyphs.step_with(&text, &mut budget, start, cheap));
        // Right after it, another symbol, a cleared screen and a redraw.
        let cross = show("✗");
        glyphs.step_with(&cross, &mut budget, start, cheap);
        assert_eq!(allowed(&glyphs, &cross), 1);
        glyphs.step_with(&show(""), &mut budget, start, cheap);
        glyphs.step_with(&text, &mut budget, start, cheap);
        assert!(complete(&glyphs));
        // A page of different ideographs.
        let page = screen(0x4e00, 2_000);
        glyphs.step_with(&page, &mut budget, start, cheap);
        assert!(!glyphs.pending());
        assert_eq!(allowed(&glyphs, &page), 2_000);
    }

    #[test]
    fn known_symbols_show_while_another_pane_uses_all_the_time() {
        let start = Instant::now();
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        let text = show("❯ ✓");
        glyphs.step_with(&text, &mut budget, start, cheap);
        Glyphs::default().step_with(&screen(0xf_0000, 500), &mut budget, start, missing);
        assert!(budget.left <= 0.0);
        glyphs.step_with(&show(""), &mut budget, start, cheap);
        glyphs.step_with(&text, &mut budget, start, cheap);
        assert_eq!(allowed(&glyphs, &text), 2);
    }

    #[test]
    fn only_cells_shaped_on_their_own_count() {
        for text in ["e\u{301}", "\x1b[8m漢\u{301}\x1b[0m", "█"] {
            assert!(!show(text).cells.iter().any(is_symbol), "{text:?}");
        }
        let wide = show("漢");
        assert_eq!(wide.cells.iter().filter(|cell| is_symbol(cell)).count(), 1);
    }

    #[test]
    fn names_are_cut_and_lose_what_is_slow_or_missing_to_draw() {
        let start = Instant::now();
        let mut budget = Budget::new();
        let costs = |text: &str| match text {
            "ñ" | "漢" | "añ漢ꯀ?" | "añ漢??" => (Some(0.002), 0.002),
            "ꯀ" => (Some(0.6), 0.6),
            _ => (None, 0.35),
        };
        let name = drawable_with("añ漢ꯀ\u{f0000}", MAX_NAME, &mut budget, start, costs);
        assert_eq!(name, "añ漢??");
        // A hostile title costs a bounded time, however long.
        let title: String = ('\u{30000}'..'\u{30100}').collect();
        let mut spent = 0.0;
        let name = drawable_with(&title, MAX_NAME, &mut budget, start, |_| {
            spent += 2.0;
            (None, 2.0)
        });
        assert_eq!(name, "?".repeat(MAX_NAME));
        assert!(spent <= BURST + 2.0, "{spent}");
    }

    #[test]
    fn a_flood_owes_little_once_it_stops() {
        let start = Instant::now();
        let ordinary = |_: &Cell| (Some(0.019), 0.019);
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        let screens = [screen(0x4e00, 256), screen(0x6e00, 256)];
        for index in 0..1_000u32 {
            let now = start + Duration::from_millis(10) * index;
            let screen = &screens[index as usize % 2];
            glyphs.step_with(screen, &mut budget, now, ordinary);
        }
        assert!(budget.left >= -BURST, "{}", budget.left);
        // Soon after, a new symbol in another pane is shown.
        let now = start + Duration::from_millis(10_200);
        let (mut other, text) = (Glyphs::default(), show("✓"));
        other.step_with(&text, &mut budget, now, cheap);
        assert_eq!(allowed(&other, &text), 1);
    }

    #[test]
    fn symbols_shown_stay_when_the_budget_forgets_them() {
        let start = Instant::now();
        let (mut budget, mut glyphs) = (Budget::new(), Glyphs::default());
        let text = show("❯ ✓");
        glyphs.step_with(&text, &mut budget, start, cheap);
        budget.known.clear();
        budget.left = -BURST;
        glyphs.step_with(&text, &mut budget, start, missing);
        assert_eq!(allowed(&glyphs, &text), 2);
        assert!(!glyphs.pending());
    }

    #[test]
    fn a_name_that_takes_long_as_a_whole_is_replaced() {
        let start = Instant::now();
        let mut budget = Budget::new();
        let costs = |text: &str| match text.chars().count() {
            1 => (Some(0.002), 0.002),
            _ => (Some(5.8), 11.6),
        };
        let name = "漢\u{941}".repeat(16);
        let drawn = drawable_with(&name, MAX_NAME, &mut budget, start, costs);
        assert_eq!(drawn, "?".repeat(32));
        // And never tried again.
        let again = drawable_with(&name, MAX_NAME, &mut budget, start, |_| {
            panic!("tried again")
        });
        assert_eq!(again, drawn);
    }

    #[test]
    fn what_is_remembered_is_bounded() {
        let mut budget = Budget::new();
        for key in 0..MAX_KNOWN as u64 + 10 {
            budget.cost(key, || (None, 0.0));
        }
        assert!(budget.known.len() <= MAX_KNOWN);
    }

    #[test]
    fn fonts_are_asked_whether_they_have_a_symbol() {
        // A noncharacter, which no font has.
        assert_eq!(try_symbol("\u{10fffe}", Font::MONOSPACE).0, None);
    }
}
