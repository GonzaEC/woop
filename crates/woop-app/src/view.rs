//! The terminal widget: draws a [`Screen`] and turns window events into
//! messages.

use iced::advanced::graphics::core::alignment::Vertical;
use iced::advanced::text::{self, Paragraph as _};
use iced::mouse::{self, ScrollDelta};
use iced::widget::canvas::{self, Action, Frame, Geometry};
use std::time::{Duration, Instant};

use iced::{Color, Event, Font, Pixels, Point, Rectangle, Renderer, Size, Theme, keyboard};
use woop_term::{
    BlockState, Cell, CursorShape, Screen, ScreenBlock, SelectionKind, SelectionPoint, TerminalSize,
};

use crate::keys;
use crate::pane::Message;
use crate::theme::{self, Palette};
use crate::ui::Icon;

/// Space between the window edge and the grid, in logical pixels.
pub const PADDING: f32 = 14.0;

/// Lines scrolled per mouse wheel notch.
const LINES_PER_NOTCH: f32 = 3.0;
/// Maximum time between clicks for them to count as a double or triple click.
const MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(400);

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// Size of one character cell, derived from the font.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Font used for the grid.
    pub font: Font,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Width of one cell.
    pub cell_width: f32,
    /// Height of one cell.
    pub cell_height: f32,
}

impl Metrics {
    /// Measures the cell size of `font` at `font_size`, with rows of the
    /// default height.
    pub fn measure(font: Font, font_size: f32) -> Self {
        Self::measure_with(font, font_size, woop_config::DEFAULT_LINE_HEIGHT)
    }

    /// Measures the cell size of `font` at `font_size`, with rows
    /// `line_height` times as high as the font, once the bundled typefaces
    /// are known to the text engine.
    pub fn measure_with(font: Font, font_size: f32, line_height: f32) -> Self {
        crate::ui::load_fonts();
        const SAMPLE: &str = "MMMMMMMMMMMMMMMMMMMM";
        let paragraph = Paragraph::with_text(text::Text {
            content: SAMPLE,
            bounds: Size::INFINITE,
            size: Pixels(font_size),
            line_height: text::LineHeight::Relative(line_height),
            font,
            align_x: text::Alignment::Left,
            align_y: Vertical::Top,
            shaping: text::Shaping::Basic,
            wrapping: text::Wrapping::None,
        });
        let bounds = paragraph.min_bounds();
        let samples = SAMPLE.chars().count() as f32;
        Self {
            font,
            font_size,
            cell_width: (bounds.width / samples).max(1.0),
            cell_height: bounds.height.ceil().max(1.0),
        }
    }

    /// Number of rows and columns that fit in `size`.
    pub fn grid_size(&self, size: Size) -> TerminalSize {
        let fit = |space: f32, cell: f32| {
            ((space - 2.0 * PADDING) / cell)
                .floor()
                .clamp(1.0, f32::from(u16::MAX))
        };
        TerminalSize::new(
            fit(size.height, self.cell_height) as u16,
            fit(size.width, self.cell_width) as u16,
        )
    }
}

/// Font for the terminal grid: the bundled one, the same on every platform
/// (ADR 0059).
pub fn default_font() -> Font {
    Font::with_name(crate::ui::MONO_FAMILY)
}

/// Canvas program that renders the terminal.
pub struct TerminalView<'a> {
    /// Screen to draw.
    pub screen: &'a Screen,
    /// Colours.
    pub palette: &'a Palette,
    /// Cell size.
    pub metrics: Metrics,
    /// What key presses mean right now.
    pub keys: keys::KeyContext,
    /// This pane has the keyboard focus; other panes ignore key presses.
    pub takes_keys: bool,
    /// The pane takes the keys and the window has the focus: the cursor
    /// is drawn solid. Otherwise a block cursor is drawn hollow (ADR 0067).
    pub cursor_lit: bool,
    /// Cached geometry, cleared whenever the screen changes.
    pub cache: &'a canvas::Cache,
    /// Rows the screen is drawn lower by, so that its last used row sits
    /// just above the command editor (ADR 0026). Clicks are read back
    /// through the same shift.
    pub shift: usize,
    /// The symbols that may be shaped with fallback fonts (ADR 0034).
    pub glyphs: &'a crate::glyphs::Glyphs,
    /// Rows of the history, drawn just above the screen.
    pub above: Option<&'a Screen>,
    /// What is searched, to mark it.
    pub search: Option<&'a woop_term::Query>,
}

/// Rows the screen is drawn lower by (ADR 0026, 0029): its unused rows at
/// the bottom while the editor's panel is shown, less the rows a completion
/// card over the grid takes, so that the card does not cover the prompt.
pub fn grid_shift(rows: usize, used: usize, panel_visible: bool, card_rows: usize) -> usize {
    if !panel_visible || used == 0 {
        return 0;
    }
    rows.saturating_sub(used).saturating_sub(card_rows)
}

/// How many rows of `screen` are in use: up to the last row holding text,
/// a coloured, inverse or decorated cell, or the cursor, whichever is
/// lower. Walks up from the bottom and stops at the first used row.
pub fn used_rows(screen: &Screen) -> usize {
    // Also a hidden one: output must not move when a program hides it.
    let cursor = screen.cursor_row.map_or(0, |row| row + 1);
    // A selection does not make a row used: selecting the rows below the
    // output would otherwise move the output while it is being selected.
    // Inverse and decorated blanks are drawn, so they are used.
    let text = (0..screen.rows)
        .rev()
        .find(|&row| !screen.row(row).iter().all(is_blank))
        .map_or(0, |row| row + 1);
    cursor.max(text)
}

/// Widget state kept by iced between frames.
#[derive(Debug, Default)]
pub struct ViewState {
    size: Option<(TerminalSize, f32)>,
    scroll_remainder: f32,
    /// The left button is held down and moves extend the selection.
    selecting: bool,
    /// Last point the selection was extended to, to skip repeated moves.
    drag_point: Option<SelectionPoint>,
    /// Time and cell of the last click, to detect double and triple clicks.
    last_click: Option<(Instant, SelectionPoint)>,
    /// Number of consecutive clicks on the same cell, from 1 to 3.
    clicks: u8,
    /// Keyboard modifiers currently held, for Alt+drag block selection.
    modifiers: keyboard::Modifiers,
}

impl ViewState {
    /// Registers a click and returns how many clicks in a row it makes.
    fn click(&mut self, point: SelectionPoint) -> u8 {
        let now = Instant::now();
        let repeated = self.last_click.is_some_and(|(time, last)| {
            now.duration_since(time) <= MULTI_CLICK_INTERVAL
                && (last.row, last.col) == (point.row, point.col)
        });
        self.clicks = if repeated { self.clicks % 3 + 1 } else { 1 };
        self.last_click = Some((now, point));
        self.clicks
    }
}

impl canvas::Program<Message> for TerminalView<'_> {
    type State = ViewState;

    fn update(
        &self,
        state: &mut ViewState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
        }
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { .. }) if !self.takes_keys => None,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) => keys::key_press(key, *modifiers, text.as_deref(), &self.keys)
                .map(|action| Action::publish(Message::Key(action)).and_capture()),
            // A right click pastes the clipboard, through the same path as
            // the paste shortcut (control characters are removed).
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if cursor.is_over(bounds) =>
            {
                Some(Action::publish(Message::PasteClicked).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let position = cursor.position_in(bounds)?;
                let point = self.selection_point(position);
                // Above the first row drawn (the output sits low, ADR 0026)
                // nothing is under the pointer: a click there only starts a
                // drag, never acts on the first row's block or word.
                let above = (position.y - PADDING) / self.metrics.cell_height < self.shift as f32;
                // On a block's bar in the left margin: a click selects its
                // output, a double click collapses or expands it, and
                // Alt+click copies its command.
                if !above
                    && position.x < PADDING
                    && let Some(block) = self.block_at_row(point.row)
                {
                    let message = match state.click(point) {
                        _ if state.modifiers.alt() => Message::CopyBlockCommand(block.id),
                        1 => Message::SelectBlockOutput(block.id),
                        2 => Message::ToggleCollapse(block.id),
                        // A third click must not undo the second.
                        _ => return Some(Action::capture()),
                    };
                    return Some(Action::publish(message).and_capture());
                }
                let kind = match state.click(point) {
                    _ if above => SelectionKind::Simple,
                    1 if state.modifiers.alt() => SelectionKind::Block,
                    1 => SelectionKind::Simple,
                    2 => SelectionKind::Word,
                    _ => SelectionKind::Line,
                };
                state.selecting = true;
                state.drag_point = Some(point);
                Some(Action::publish(Message::SelectionStarted(point, kind)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.selecting => {
                let point =
                    self.selection_point(Point::new(position.x - bounds.x, position.y - bounds.y));
                (state.drag_point != Some(point)).then(|| {
                    state.drag_point = Some(point);
                    Action::publish(Message::SelectionExtended(point)).and_capture()
                })
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.selecting => {
                state.selecting = false;
                state.drag_point = None;
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let lines = match delta {
                    ScrollDelta::Lines { y, .. } => y * LINES_PER_NOTCH,
                    ScrollDelta::Pixels { y, .. } => y / self.metrics.cell_height,
                } + state.scroll_remainder;
                let whole = lines.trunc();
                state.scroll_remainder = lines - whole;
                (whole != 0.0).then(|| Action::publish(Message::Scroll(whole as i32)).and_capture())
            }
            _ => {
                let size = (self.metrics.grid_size(bounds.size()), bounds.width);
                (state.size != Some(size)).then(|| {
                    state.size = Some(size);
                    Action::publish(Message::Resized(size.0, size.1))
                })
            }
        }
    }

    fn mouse_interaction(
        &self,
        state: &ViewState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.selecting || cursor.is_over(bounds) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        _state: &ViewState,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            frame.fill_rectangle(Point::ORIGIN, frame.size(), self.palette.background);
            self.draw_failures(frame);
            let hidden = hidden_prompt(
                self.screen,
                self.keys.editor_active && self.search.is_none(),
            );
            for row in 0..hidden.unwrap_or(self.screen.rows) {
                self.draw_row(frame, row);
            }
            if let Some(above) = self.above {
                let rows = TerminalView {
                    screen: above,
                    shift: self.shift.saturating_sub(above.rows),
                    above: None,
                    keys: self.keys.clone(),
                    ..*self
                };
                for row in 0..above.rows {
                    rows.draw_row(frame, row);
                }
            }
            self.draw_blocks(frame);
            self.draw_matches(frame);
            self.draw_cursor(frame);
        });
        vec![geometry]
    }
}

/// Resolved colours and font of a cell.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    fg: Color,
    bg: Color,
    font: Font,
}

impl TerminalView<'_> {
    fn origin(&self, row: usize, col: usize) -> Point {
        Point::new(
            PADDING + col as f32 * self.metrics.cell_width,
            PADDING + (row + self.shift) as f32 * self.metrics.cell_height,
        )
    }

    /// Converts a position relative to the widget into the cell under it.
    /// Positions outside the grid are clamped to its edges, so dragging past
    /// them selects up to the first or last cell.
    fn selection_point(&self, position: Point) -> SelectionPoint {
        let metrics = self.metrics;
        // Rows drawn below the frame are out of view: a drag past the bottom
        // stops at the last row shown.
        let last_row = self
            .screen
            .rows
            .saturating_sub(self.shift)
            .saturating_sub(1);
        let last_col = self.screen.cols.saturating_sub(1);
        let x = ((position.x - PADDING) / metrics.cell_width).max(0.0);
        let y = ((position.y - PADDING) / metrics.cell_height - self.shift as f32).max(0.0);
        let col = x.floor() as usize;
        SelectionPoint {
            row: (y.floor() as usize).min(last_row),
            col: col.min(last_col),
            right_half: col > last_col || x.fract() >= 0.5,
        }
    }

    fn look(&self, cell: &Cell) -> Look {
        let style = cell.style;
        let mut fg = self.palette.resolve(cell.fg, style.bold);
        let mut bg = self.palette.resolve(cell.bg, false);
        if style.inverse {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.selected {
            bg = self.palette.selection;
        }
        if style.dim {
            fg = theme::dim(fg, bg);
        }
        if style.hidden {
            fg = bg;
        }
        let font = crate::glyphs::variant(self.metrics.font, cell);
        Look { fg, bg, font }
    }

    /// How many cells of `row` belong to a prompt, which stands back so that
    /// the command after it stands out (ADR 0040).
    fn prompt_cells(&self, row: usize) -> usize {
        let prompt = self.screen.blocks.iter().find_map(|block| {
            let (start, input) = (block.prompt_row?, block.input?);
            (block.state != BlockState::Prompt && start <= row && row <= input.0).then_some(input)
        });
        match prompt {
            Some((last, col)) if row == last => col,
            Some(_) => self.screen.cols,
            None => 0,
        }
    }

    /// The look of the cell at `col`, of a row whose first `prompt` cells
    /// are a prompt.
    fn look_at(&self, cell: &Cell, col: usize, prompt: usize) -> Look {
        let mut look = self.look(cell);
        if col < prompt {
            look.fg = theme::faint(look.fg, look.bg, theme::Faint::Prompt);
        }
        look
    }

    fn draw_row(&self, frame: &mut Frame, row: usize) {
        let cells = self.screen.row(row);
        let metrics = self.metrics;

        // Backgrounds: one rectangle per run of equal, non-default colour.
        let mut col = 0;
        while col < cells.len() {
            let bg = self.look(&cells[col]).bg;
            let start = col;
            while col < cells.len() && self.look(&cells[col]).bg == bg {
                col += 1;
            }
            if bg != self.palette.background {
                frame.fill_rectangle(
                    self.origin(row, start),
                    Size::new(
                        (col - start) as f32 * metrics.cell_width,
                        metrics.cell_height,
                    ),
                    bg,
                );
            }
        }

        // Text: one draw call per run of ASCII cells sharing colour and font.
        // Other characters are drawn on their own, in their cell: block
        // elements as rectangles that fill it exactly, the rest shaped with
        // fallback fonts, since the grid's font may lack them (ADR 0032).
        // Wide characters are drawn on their own too, so they cannot shift
        // the characters after them.
        let mut run = String::new();
        let mut run_start = 0;
        let mut run_look: Option<Look> = None;
        let prompt = self.prompt_cells(row);
        for (col, cell) in cells.iter().enumerate() {
            if cell.spacer {
                continue;
            }
            let look = self.look_at(cell, col, prompt);
            if !cell.ch.is_ascii() {
                self.flush_text(frame, row, run_start, &mut run, run_look);
                self.draw_glyph(frame, row, col, cell, look);
                self.draw_decorations(frame, row, col, cell, look);
                continue;
            }
            let breaks_run = cell.wide
                || run_look
                    .is_some_and(|current| current.fg != look.fg || current.font != look.font);
            if breaks_run {
                self.flush_text(frame, row, run_start, &mut run, run_look);
            }
            if run.is_empty() {
                run_start = col;
                run_look = Some(look);
            }
            run.push(cell.ch);
            run.extend(&cell.combining);
            if cell.wide {
                self.flush_text(frame, row, run_start, &mut run, run_look);
            }
            self.draw_decorations(frame, row, col, cell, look);
        }
        self.flush_text(frame, row, run_start, &mut run, run_look);
    }

    /// How a symbol is shaped: with fallback fonts if it may be, and
    /// cheaply until its turn (ADR 0034).
    fn shaping(&self, cell: &Cell) -> text::Shaping {
        if self.glyphs.allows(cell) {
            text::Shaping::Advanced
        } else {
            text::Shaping::Basic
        }
    }

    /// Draws one non-ASCII cell: a block element as rectangles filling the
    /// cell, anything else shaped with fallback fonts at the cell's place.
    fn draw_glyph(&self, frame: &mut Frame, row: usize, col: usize, cell: &Cell, look: Look) {
        let origin = self.origin(row, col);
        let width = self.metrics.cell_width * if cell.wide { 2.0 } else { 1.0 };
        let height = self.metrics.cell_height;
        if let Some((rects, alpha)) = block_rects(cell.ch) {
            let color = Color {
                a: look.fg.a * alpha,
                ..look.fg
            };
            for [x0, y0, x1, y1] in rects.into_iter().flatten() {
                frame.fill_rectangle(
                    Point::new(origin.x + x0 * width, origin.y + y0 * height),
                    Size::new((x1 - x0) * width, (y1 - y0) * height),
                    color,
                );
            }
            return;
        }
        // Symbols in the background's colour are drawn all the same: those
        // allowed must stay in the text cache, or output could hide and
        // reveal them to have them all shaped again at once (ADR 0034).
        let shaping = self.shaping(cell);
        if cell.ch == ' ' || (look.fg == look.bg && shaping == text::Shaping::Basic) {
            return;
        }
        let mut content = String::with_capacity(4);
        content.push(cell.ch);
        content.extend(&cell.combining);
        frame.fill_text(canvas::Text {
            content,
            position: origin,
            color: look.fg,
            size: Pixels(self.metrics.font_size),
            line_height: text::LineHeight::Absolute(Pixels(height)),
            font: look.font,
            align_y: Vertical::Top,
            shaping,
            ..canvas::Text::default()
        });
    }

    fn flush_text(
        &self,
        frame: &mut Frame,
        row: usize,
        col: usize,
        run: &mut String,
        look: Option<Look>,
    ) {
        if let Some(look) = look
            && !run.trim().is_empty()
        {
            frame.fill_text(canvas::Text {
                content: run.clone(),
                position: self.origin(row, col),
                color: look.fg,
                size: Pixels(self.metrics.font_size),
                line_height: text::LineHeight::Absolute(Pixels(self.metrics.cell_height)),
                font: look.font,
                align_y: Vertical::Top,
                shaping: text::Shaping::Basic,
                ..canvas::Text::default()
            });
        }
        run.clear();
    }

    fn draw_decorations(&self, frame: &mut Frame, row: usize, col: usize, cell: &Cell, look: Look) {
        let origin = self.origin(row, col);
        let width = self.metrics.cell_width * if cell.wide { 2.0 } else { 1.0 };
        let line = (self.metrics.font_size / 14.0).max(1.0);
        if cell.style.underline {
            let y = origin.y + self.metrics.cell_height - line * 2.0;
            frame.fill_rectangle(Point::new(origin.x, y), Size::new(width, line), look.fg);
        }
        if cell.style.strikethrough {
            let y = origin.y + self.metrics.cell_height / 2.0;
            frame.fill_rectangle(Point::new(origin.x, y), Size::new(width, line), look.fg);
        }
    }

    /// The block covering screen `row`, if any.
    fn block_at_row(&self, row: usize) -> Option<&ScreenBlock> {
        self.screen
            .blocks
            .iter()
            .find(|block| block.rows.contains(&row))
    }

    /// Draws an edge along each block, of the colour of how its command
    /// ended, and writes its result and duration at the end of the prompt's
    /// row when it has room (ADR 0063).
    fn draw_blocks(&self, frame: &mut Frame) {
        let hidden = hidden_prompt(
            self.screen,
            self.keys.editor_active && self.search.is_none(),
        );
        let metrics = self.metrics;
        let style = crate::ui::Style::from(self.palette);
        let mut blocks = self.screen.blocks.iter().peekable();
        while let Some(block) = blocks.next() {
            // Also for a block whose prompt is above the view.
            if let Some(edge) = edge(block.state, block.exit_code)
                && !block.rows.is_empty()
            {
                let top = self.origin(block.rows.start, 0).y + 1.0;
                let bottom = self.origin(block.rows.end, 0).y - EDGE_GAP;
                if bottom > top {
                    let color = match edge {
                        Edge::Running => style.accent,
                        Edge::Passed => self.palette.success,
                        Edge::Failed => self.palette.failure,
                        Edge::Unknown => style.line,
                    };
                    // A plain rectangle: no path to build for each block.
                    frame.fill_rectangle(
                        Point::new(EDGE_X, top.round()),
                        Size::new(EDGE_WIDTH, (bottom - top).round()),
                        color,
                    );
                }
            }
            let Some(row) = block.prompt_row else {
                continue;
            };
            // Of several blocks on a row, the last one.
            if blocks
                .peek()
                .is_some_and(|next| next.prompt_row == Some(row))
            {
                continue;
            }
            if hidden == Some(row) {
                continue;
            }
            let failed = block.exit_code.is_some_and(|code| code != 0);
            let color = match block.state {
                _ if failed => style.failure,
                BlockState::Running => style.accent,
                _ => style.muted,
            };
            let label = block_label(block);
            if label.is_empty() {
                continue;
            }
            // Only where the prompt row is blank, so text is never hidden.
            let cols = label.chars().count() + 2;
            let cells = self.screen.row(row);
            if cols < cells.len()
                && cells[cells.len() - cols..]
                    .iter()
                    .all(|cell| cell.ch == ' ')
            {
                let place = Point::new(frame.width() - PADDING, self.origin(row, 0).y);
                frame.fill_text(canvas::Text {
                    content: label,
                    position: Point::new(place.x, place.y + metrics.cell_height / 2.0),
                    color,
                    size: Pixels(crate::ui::SMALL),
                    font: crate::ui::font(),
                    align_x: text::Alignment::Right,
                    align_y: Vertical::Center,
                    shaping: text::Shaping::Basic,
                    ..canvas::Text::default()
                });
            }
        }
    }

    /// Washes what the search finds on the screen, over the text.
    fn draw_matches(&self, frame: &mut Frame) {
        let Some(query) = self.search else {
            return;
        };
        let places = query.places(self.screen);
        // The current match is the selected one, in every row it takes.
        let current = places
            .iter()
            .find(|(_, row, columns)| self.screen.cell(*row, columns.start).selected)
            .map(|&(number, ..)| number);
        for (number, row, columns) in places {
            let wash = Color {
                a: if current == Some(number) { 0.45 } else { 0.18 },
                ..self.palette.warning
            };
            frame.fill_rectangle(
                self.origin(row, columns.start),
                Size::new(
                    columns.len() as f32 * self.metrics.cell_width,
                    self.metrics.cell_height,
                ),
                wash,
            );
        }
    }

    /// Washes failed blocks lightly, under the text, from their edge on
    /// (ADR 0063).
    fn draw_failures(&self, frame: &mut Frame) {
        let tint = theme::mix(self.palette.background, self.palette.failure, 0.06);
        let mut washed = None;
        for block in &self.screen.blocks {
            if edge(block.state, block.exit_code) == Some(Edge::Failed)
                && !block.rows.is_empty()
                && washed != Some(block.rows.start)
            {
                washed = Some(block.rows.start);
                let top = self.origin(block.rows.start, 0).y + 1.0;
                let bottom = self.origin(block.rows.end, 0).y - EDGE_GAP;
                if bottom > top {
                    frame.fill_rectangle(
                        Point::new(EDGE_X, top.round()),
                        Size::new(
                            frame.width() - EDGE_X - PADDING / 2.0,
                            (bottom - top).round(),
                        ),
                        tint,
                    );
                }
            }
        }
    }

    fn draw_cursor(&self, frame: &mut Frame) {
        // The command editor shows its own cursor; two would be confusing.
        if self.keys.editor_active {
            return;
        }
        let Some(cursor) = self.screen.cursor else {
            return;
        };
        let cell = self.screen.cell(cursor.row, cursor.col);
        let origin = self.origin(cursor.row, cursor.col);
        let width = self.metrics.cell_width * if cell.wide { 2.0 } else { 1.0 };
        let height = self.metrics.cell_height;
        let thickness = (self.metrics.font_size / 7.0).max(2.0).round();
        let color = self.palette.cursor;

        let shape = drawn_shape(cursor.shape, self.cursor_lit);
        match shape {
            CursorShape::Block => {
                frame.fill_rectangle(origin, Size::new(width, height), color);
                if !cell.ch.is_whitespace() {
                    let mut run = cell.ch.to_string();
                    let look = Look {
                        fg: self.palette.background,
                        ..self.look(cell)
                    };
                    self.flush_text(frame, cursor.row, cursor.col, &mut run, Some(look));
                }
            }
            CursorShape::HollowBlock => {
                let edges = [
                    (origin, Size::new(width, 1.0)),
                    (
                        Point::new(origin.x, origin.y + height - 1.0),
                        Size::new(width, 1.0),
                    ),
                    (origin, Size::new(1.0, height)),
                    (
                        Point::new(origin.x + width - 1.0, origin.y),
                        Size::new(1.0, height),
                    ),
                ];
                for (position, size) in edges {
                    frame.fill_rectangle(position, size, color);
                }
            }
            CursorShape::Underline => frame.fill_rectangle(
                Point::new(origin.x, origin.y + height - thickness),
                Size::new(width, thickness),
                color,
            ),
            CursorShape::Beam => frame.fill_rectangle(origin, Size::new(thickness, height), color),
        }
    }
}

/// The shape the cursor is drawn with: the one the program asked for, but
/// a block only as its outline while the pane takes no keys or the window
/// has no focus (ADR 0067), so that the cursor says where typing goes.
fn drawn_shape(shape: CursorShape, lit: bool) -> CursorShape {
    match shape {
        CursorShape::Block if !lit => CursorShape::HollowBlock,
        shape => shape,
    }
}

/// The actions of a block, shown on its prompt's row under the pointer, from
/// left to right.
const TOOLS: [Icon; 4] = [Icon::Copy, Icon::Output, Icon::Rerun, Icon::Fold];

/// Width of one action.
const TOOL_WIDTH: f32 = 28.0;

/// The message an action of a block sends.
fn tool_message(tool: Icon, block: u64) -> Message {
    match tool {
        Icon::Output => Message::CopyBlockOutput(block),
        Icon::Rerun => Message::EditBlockCommand(block),
        Icon::Fold => Message::ToggleCollapse(block),
        _ => Message::CopyBlockCommand(block),
    }
}

impl TerminalView<'_> {
    /// The finished block under `position` whose prompt is in view, and the
    /// place of its actions.
    fn tools(&self, position: Point, width: f32) -> Option<(u64, Rectangle)> {
        let row = (position.y - PADDING) / self.metrics.cell_height - self.shift as f32;
        let all = TOOLS.len() as f32 * TOOL_WIDTH;
        // They would cover the command.
        if row < 0.0 || width < 3.0 * all {
            return None;
        }
        let block = self.block_at_row(row as usize)?;
        let prompt = block.prompt_row?;
        if block.state != BlockState::Finished {
            return None;
        }
        let size = Size::new(all, self.metrics.cell_height + 4.0);
        let place = Point::new(width - PADDING - size.width, self.origin(prompt, 0).y - 2.0);
        Some((block.id, Rectangle::new(place, size)))
    }

    /// The action under `position`, and its block.
    fn tool_at(&self, position: Point, width: f32) -> Option<(u64, Icon)> {
        let (block, place) = self.tools(position, width)?;
        if !place.contains(position) {
            return None;
        }
        let index = ((position.x - place.x) / TOOL_WIDTH) as usize;
        TOOLS.get(index).map(|&tool| (block, tool))
    }

    fn draw_tools(&self, frame: &mut Frame, position: Point) {
        let style = crate::ui::Style::from(self.palette);
        let Some((_, place)) = self.tools(position, frame.width()) else {
            return;
        };
        let under = self.tool_at(position, frame.width());
        if let Some((_, tool)) = under {
            let name = match tool {
                Icon::Output => "Copy output",
                Icon::Rerun => "Edit and run again",
                Icon::Fold => "Collapse or expand",
                _ => "Copy command",
            };
            let width = name.len() as f32 * crate::ui::SMALL * 0.56 + 16.0;
            let left = Point::new(place.x - width - 4.0, place.y);
            let back = Size::new(width, place.height);
            let back = canvas::Path::rounded_rectangle(left, back, crate::ui::RADIUS.into());
            frame.fill(&back, theme::mix(style.panel, style.text, 0.06));
            frame.fill_text(canvas::Text {
                content: name.to_owned(),
                position: Point::new(left.x + width / 2.0, place.center_y()),
                color: style.text,
                size: Pixels(crate::ui::SMALL),
                font: crate::ui::font(),
                align_x: text::Alignment::Center,
                align_y: Vertical::Center,
                shaping: text::Shaping::Basic,
                ..canvas::Text::default()
            });
        }
        let card = canvas::Path::rounded_rectangle(
            place.position(),
            place.size(),
            crate::ui::RADIUS.into(),
        );
        frame.fill(&card, theme::mix(style.panel, style.text, 0.06));
        for (index, icon) in TOOLS.into_iter().enumerate() {
            let left = place.x + index as f32 * TOOL_WIDTH;
            let color = match under {
                Some((_, tool)) if tool == icon => style.text,
                _ => style.muted,
            };
            let corner = Point::new(
                left + (TOOL_WIDTH - 14.0) / 2.0,
                place.y + (place.height - 14.0) / 2.0,
            );
            icon.draw(frame, corner, 14.0, color);
        }
    }
}

/// The actions of the block under the pointer, over the grid on a layer of
/// their own: within one layer, text is drawn over every shape.
pub struct BlockTools<'a>(pub TerminalView<'a>);

impl canvas::Program<Message> for BlockTools<'_> {
    /// The block under the pointer, and the action of it.
    type State = Option<(u64, Option<Icon>)>;

    fn update(
        &self,
        hovered: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let position = cursor.position_in(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let (block, tool) = self.0.tool_at(position?, bounds.width)?;
                // Only what is drawn: output may have moved under a pointer
                // that did not.
                if *hovered != Some((block, Some(tool))) {
                    return None;
                }
                Some(Action::publish(tool_message(tool, block)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let place = position.and_then(|at| self.0.tools(at, bounds.width));
                let tool = position.and_then(|at| self.0.tool_at(at, bounds.width));
                let now = place.map(|(block, _)| (block, tool.map(|(_, tool)| tool)));
                (*hovered != now).then(|| {
                    *hovered = now;
                    Action::request_redraw()
                })
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        _hovered: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let tool = cursor
            .position_in(bounds)
            .and_then(|at| self.0.tool_at(at, bounds.width));
        match tool {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::default(),
        }
    }

    fn draw(
        &self,
        hovered: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let Some(position) = cursor.position_in(bounds).filter(|_| hovered.is_some()) else {
            return Vec::new();
        };
        let mut frame = Frame::new(renderer, bounds.size());
        self.0.draw_tools(&mut frame, position);
        vec![frame.into_geometry()]
    }
}

/// The command of the block whose prompt is above the view, kept over its
/// first rows, with where it ran and how it ended (ADR 0037, 0042). Clicking
/// it goes to the prompt.
pub fn strip<'a>(
    command: &str,
    place: Option<&str>,
    block: &ScreenBlock,
    palette: &Palette,
    metrics: Metrics,
) -> iced::Element<'a, Message> {
    use crate::ui;
    let style = ui::Style::from(palette);
    let failed = block.exit_code.is_some_and(|code| code != 0);
    let color = match block.state {
        BlockState::Running => style.accent,
        _ if failed => style.failure,
        _ => style.muted,
    };
    // Already checked against the budget for symbols.
    let command = iced::widget::text(command.to_owned())
        .font(Font {
            weight: iced::font::Weight::Bold,
            ..metrics.font
        })
        .size(metrics.font_size)
        .color(style.text)
        .wrapping(text::Wrapping::None);
    let command = iced::widget::container(command)
        .width(iced::Length::Fill)
        .clip(true);
    let mut line = iced::widget::row![command]
        .spacing(14)
        .align_y(iced::alignment::Vertical::Center);
    if let Some(place) = place {
        let place = iced::widget::row![
            ui::Icon::Folder.view(13.0, style.muted),
            ui::label(ui::cut(place, 140.0), ui::SMALL, style.muted),
        ]
        .spacing(5)
        .align_y(iced::alignment::Vertical::Center);
        line = line.push(place);
    }
    let result = block_label(block);
    if !result.is_empty() {
        line = line.push(ui::label(result, ui::SMALL, color));
    }
    let line = iced::widget::container(line)
        .width(iced::Length::Fill)
        .padding([7.0, PADDING])
        .clip(true)
        .style(ui::surface(style.card, style.line, ui::RADIUS));
    iced::widget::mouse_area(line)
        .interaction(mouse::Interaction::Pointer)
        .on_press(Message::StripClicked)
        .into()
}

/// Whether a cell shows nothing. Blanks with a colour of their own, inverse
/// or decorated are drawn, so they show something.
fn is_blank(cell: &Cell) -> bool {
    cell.ch == ' '
        && cell.combining.is_empty()
        && cell.bg == woop_term::Color::Background
        && !cell.style.inverse
        && !cell.style.underline
        && !cell.style.strikethrough
}

/// Rows in use above `row`, without the blank ones that end them.
pub fn used_rows_above(screen: &Screen, row: usize) -> usize {
    (0..row.min(screen.rows))
        .rev()
        .find(|&row| !screen.row(row).iter().all(is_blank))
        .map_or(0, |row| row + 1)
}

/// The row of the prompt that waits for the command written in the editor,
/// which shows where it will run and stands for it (ADR 0040). Only if
/// nothing is shown after it: output can leave text there, which must not
/// go unseen.
pub fn hidden_prompt(screen: &Screen, editor_active: bool) -> Option<usize> {
    let waiting = screen.awaiting_command.filter(|_| editor_active)?;
    let block = screen.blocks.iter().find(|block| block.id == waiting)?;
    let (prompt, (row, col)) = (block.prompt_row?, block.input?);
    // On one row, and from its start: what else is there is output.
    if prompt != row || block.prompt_col != 0 {
        return None;
    }
    let rest = screen.row(row).get(col..)?.iter().all(is_blank);
    let below = (row + 1..screen.rows).all(|row| screen.row(row).iter().all(is_blank));
    (rest && below).then_some(prompt)
}

/// Up to three rectangles in fractions of a cell, `[x0, y0, x1, y1]`.
type BlockRects = [Option<[f32; 4]>; 3];

/// The rectangles a block element (U+2580 to U+259F) fills in its cell, as
/// fractions of the cell `[x0, y0, x1, y1]`, and the opacity they are drawn
/// with (below 1 for the shades). `None` for other characters.
fn block_rects(ch: char) -> Option<(BlockRects, f32)> {
    let one = |rect: [f32; 4]| [Some(rect), None, None];
    let full = |rect: [f32; 4]| Some((one(rect), 1.0));
    let eighth = |n: u32| n as f32 / 8.0;
    // Quadrants: upper left, upper right, lower left, lower right.
    let quadrants = |bits: u8| {
        let all = [
            [0.0, 0.0, 0.5, 0.5],
            [0.5, 0.0, 1.0, 0.5],
            [0.0, 0.5, 0.5, 1.0],
            [0.5, 0.5, 1.0, 1.0],
        ];
        let mut rects: BlockRects = [None; 3];
        let set = (0..4)
            .filter(|bit| bits & (1 << bit) != 0)
            .map(|bit| all[bit]);
        for (slot, rect) in rects.iter_mut().zip(set) {
            *slot = Some(rect);
        }
        Some((rects, 1.0))
    };
    match ch {
        '\u{2580}' => full([0.0, 0.0, 1.0, 0.5]),
        // Lower one to seven eighths, then the full block.
        '\u{2581}'..='\u{2588}' => {
            let n = ch as u32 - 0x2580;
            full([0.0, 1.0 - eighth(n), 1.0, 1.0])
        }
        // Left seven eighths down to one eighth.
        '\u{2589}'..='\u{258f}' => {
            let n = 8 - (ch as u32 - 0x2588);
            full([0.0, 0.0, eighth(n), 1.0])
        }
        '\u{2590}' => full([0.5, 0.0, 1.0, 1.0]),
        '\u{2591}' => Some((one([0.0, 0.0, 1.0, 1.0]), 0.25)),
        '\u{2592}' => Some((one([0.0, 0.0, 1.0, 1.0]), 0.5)),
        '\u{2593}' => Some((one([0.0, 0.0, 1.0, 1.0]), 0.75)),
        '\u{2594}' => full([0.0, 0.0, 1.0, eighth(1)]),
        '\u{2595}' => full([1.0 - eighth(1), 0.0, 1.0, 1.0]),
        '\u{2596}' => quadrants(0b0100),
        '\u{2597}' => quadrants(0b1000),
        '\u{2598}' => quadrants(0b0001),
        '\u{2599}' => quadrants(0b1101),
        '\u{259a}' => quadrants(0b1001),
        '\u{259b}' => quadrants(0b0111),
        '\u{259c}' => quadrants(0b1011),
        '\u{259d}' => quadrants(0b0010),
        '\u{259e}' => quadrants(0b0110),
        '\u{259f}' => quadrants(0b1110),
        _ => None,
    }
}

/// Where a block's edge is drawn, in the padding left of the grid.
const EDGE_X: f32 = PADDING - 8.0;

/// How wide a block's edge is.
const EDGE_WIDTH: f32 = 2.0;

/// The space between a block's edge and the next block.
const EDGE_GAP: f32 = 4.0;

/// What a block's edge says about its command (ADR 0063).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    /// It is running.
    Running,
    /// It ended with exit code 0.
    Passed,
    /// It ended with another exit code.
    Failed,
    /// It ended, and the shell did not say how.
    Unknown,
}

/// The edge of a block in `state`: none while its command is typed.
fn edge(state: BlockState, exit_code: Option<i32>) -> Option<Edge> {
    match (state, exit_code) {
        (BlockState::Prompt, _) => None,
        (BlockState::Running, _) => Some(Edge::Running),
        (BlockState::Finished, Some(0)) => Some(Edge::Passed),
        (BlockState::Finished, Some(_)) => Some(Edge::Failed),
        (BlockState::Finished, None) => Some(Edge::Unknown),
    }
}

/// Text shown at the end of a block's prompt row: the exit code when the
/// command failed, and how long it ran.
fn block_label(block: &ScreenBlock) -> String {
    result_label(block.state, block.exit_code, block.duration)
}

/// How a command ended, in words.
pub fn result_label(
    state: BlockState,
    exit_code: Option<i32>,
    duration: Option<Duration>,
) -> String {
    match (state, exit_code, duration.map(format_duration)) {
        (BlockState::Running, ..) => "Running".to_owned(),
        (_, Some(code), Some(time)) if code != 0 => format!("Exit code {code} · {time}"),
        (_, Some(code), None) if code != 0 => format!("Exit code {code}"),
        (_, Some(_), Some(time)) => time,
        (_, None, Some(time)) => time,
        _ => String::new(),
    }
}

/// Formats a command's duration compactly: `850 ms`, `4.2 s`, `3m 07s`.
pub fn format_duration(duration: Duration) -> String {
    let millis = duration.as_millis();
    if millis < 1_000 {
        format!("{millis} ms")
    } else if millis < 60_000 {
        format!("{:.1} s", duration.as_secs_f32())
    } else {
        let seconds = duration.as_secs();
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The area of a block element's rectangles, as a fraction of the cell.
    fn coverage(ch: char) -> f32 {
        let (rects, _) = block_rects(ch).expect("a block element");
        rects
            .iter()
            .flatten()
            .map(|[x0, y0, x1, y1]| (x1 - x0) * (y1 - y0))
            .sum()
    }

    #[test]
    fn block_elements_fill_their_cell_exactly() {
        // Full, halves and eighths.
        assert_eq!(coverage('\u{2588}'), 1.0);
        assert_eq!(coverage('\u{2580}'), 0.5);
        assert_eq!(coverage('\u{2584}'), 0.5);
        assert_eq!(coverage('\u{258c}'), 0.5);
        assert_eq!(coverage('\u{2590}'), 0.5);
        assert_eq!(coverage('\u{2581}'), 0.125);
        assert_eq!(coverage('\u{258f}'), 0.125);
        // Quadrants: one, two or three of them.
        assert_eq!(coverage('\u{2598}'), 0.25);
        assert_eq!(coverage('\u{259a}'), 0.5);
        assert_eq!(coverage('\u{259b}'), 0.75);
        assert_eq!(
            block_rects('\u{259b}').expect("block").0,
            [
                Some([0.0, 0.0, 0.5, 0.5]),
                Some([0.5, 0.0, 1.0, 0.5]),
                Some([0.0, 0.5, 0.5, 1.0]),
            ]
        );
        // Shades cover the cell, faintly.
        assert_eq!(block_rects('\u{2592}').expect("shade").1, 0.5);
        // Every element of the range is drawn; nothing else is.
        for ch in '\u{2580}'..='\u{259f}' {
            assert!(block_rects(ch).is_some(), "{ch:?}");
        }
        for ch in ['a', '\u{257f}', '\u{25a0}', '\u{276f}'] {
            assert!(block_rects(ch).is_none(), "{ch:?}");
        }
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(Duration::from_millis(850)), "850 ms");
        assert_eq!(format_duration(Duration::from_millis(4_230)), "4.2 s");
        assert_eq!(format_duration(Duration::from_secs(187)), "3m 07s");
    }

    fn at_prompt(output: &str) -> Screen {
        let mut terminal = woop_term::Terminal::new(TerminalSize::new(8, 30));
        let prompt = "\x1b]133;A\x07me@here> \x1b]133;B\x07";
        let run = format!("{prompt}ls\r\n\x1b]133;C\x07{output}\x1b]133;D;0\x07{prompt}");
        terminal.advance(run.as_bytes());
        terminal.screen()
    }

    #[test]
    fn the_waiting_prompt_is_hidden_only_if_nothing_shows_after_it() {
        let screen = at_prompt("one\r\ntwo\r\n");
        assert_eq!(hidden_prompt(&screen, true), Some(3));
        assert_eq!(hidden_prompt(&screen, false), None);
        assert_eq!(used_rows_above(&screen, 3), 3);
        // Output that left the cursor above its own text, or on the first
        // row, does not get that text hidden.
        for up in ["\x1b[2;1H", "\x1b[H"] {
            let screen = at_prompt(&format!("one\r\ntwo\r\nthree\r\n{up}"));
            assert_eq!(hidden_prompt(&screen, true), None, "{up:?}");
        }
        // Nor a row that only has a colour.
        let screen = at_prompt("one\r\ntwo\r\n\x1b[41m   \x1b[0m\x1b[3;1H");
        assert_eq!(hidden_prompt(&screen, true), None);
    }

    #[test]
    fn output_on_the_row_of_the_prompt_is_never_hidden() {
        // Without a final line break, the prompt follows the output.
        let screen = at_prompt("no newline");
        assert_eq!(hidden_prompt(&screen, true), None);
        // A prompt of two rows, over text that was there.
        let mut terminal = woop_term::Terminal::new(TerminalSize::new(8, 30));
        let first = "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07one\r\ntwo\x1b[2;1H";
        terminal.advance(first.as_bytes());
        terminal.advance(b"\x1b]133;D;0\x07\x1b]133;A\x07~\r\n$ \x1b[K\x1b]133;B\x07");
        assert_eq!(hidden_prompt(&terminal.screen(), true), None);
    }

    #[test]
    fn coloured_blank_rows_are_in_use() {
        let screen = at_prompt("one\r\n\x1b[41m    \x1b[0m\r\n");
        let prompt = hidden_prompt(&screen, true).expect("hidden");
        assert_eq!(used_rows_above(&screen, prompt), 3);
        let screen = at_prompt("one\r\n\r\n");
        let prompt = hidden_prompt(&screen, true).expect("hidden");
        assert_eq!(used_rows_above(&screen, prompt), 2);
    }

    #[test]
    fn a_block_s_edge_says_how_its_command_ended() {
        use BlockState::{Finished, Prompt, Running};
        assert_eq!(edge(Prompt, None), None, "still being typed");
        assert_eq!(edge(Running, None), Some(Edge::Running));
        assert_eq!(edge(Finished, Some(0)), Some(Edge::Passed));
        assert_eq!(edge(Finished, Some(1)), Some(Edge::Failed));
        assert_eq!(edge(Finished, Some(-1)), Some(Edge::Failed));
        assert_eq!(edge(Finished, None), Some(Edge::Unknown));
    }

    #[test]
    fn labels_show_failures_and_durations() {
        let block = |state, exit_code, duration| ScreenBlock {
            id: 1,
            prompt_row: Some(0),
            prompt_col: 0,
            input: None,
            rows: 0..1,
            state,
            exit_code,
            duration,
            collapsed: false,
        };
        let second = Some(Duration::from_secs(1));
        assert_eq!(
            block_label(&block(BlockState::Finished, Some(0), second)),
            "1.0 s"
        );
        assert_eq!(
            block_label(&block(BlockState::Finished, Some(2), second)),
            "Exit code 2 · 1.0 s"
        );
        assert_eq!(
            block_label(&block(BlockState::Finished, Some(2), None)),
            "Exit code 2"
        );
        assert_eq!(
            block_label(&block(BlockState::Running, None, None)),
            "Running"
        );
        // Without an exit status, only the time, and nothing without either.
        assert_eq!(
            block_label(&block(BlockState::Finished, None, second)),
            "1.0 s"
        );
        assert_eq!(block_label(&block(BlockState::Finished, Some(0), None)), "");
    }

    fn metrics() -> Metrics {
        Metrics {
            font: Font::MONOSPACE,
            font_size: 14.0,
            cell_width: 8.0,
            cell_height: 18.0,
        }
    }

    #[test]
    fn grid_size_accounts_for_padding() {
        let size = metrics().grid_size(Size::new(
            8.0 * 80.0 + 2.0 * PADDING,
            18.0 * 24.0 + 2.0 * PADDING,
        ));
        assert_eq!(size, TerminalSize::new(24, 80));
    }

    #[test]
    fn grid_size_has_a_minimum() {
        // A tiny window still gets a grid wide enough for wide characters.
        let size = metrics().grid_size(Size::ZERO);
        assert_eq!((size.rows, size.cols), (1, woop_term::MIN_COLUMNS));
    }

    #[test]
    fn selection_points_are_clamped_to_the_grid() {
        let screen = woop_term::Terminal::new(TerminalSize::new(24, 80)).screen();
        let palette = Palette::default();
        let cache = canvas::Cache::new();
        let view = TerminalView {
            screen: &screen,
            palette: &palette,
            metrics: metrics(),
            keys: keys::KeyContext {
                mode: woop_term::TerminalMode::default(),
                has_selection: false,
                shortcuts: keys::Shortcuts::platform(),
                bindings: std::sync::Arc::default(),
                editor_active: false,
            },
            takes_keys: true,
            cursor_lit: true,
            cache: &cache,
            shift: 0,
            glyphs: &crate::glyphs::Glyphs::default(),
            search: None,
            above: None,
        };

        let inside = view.selection_point(Point::new(
            PADDING + 8.0 * 3.0 + 5.0,
            PADDING + 18.0 * 2.0 + 1.0,
        ));
        assert_eq!(
            inside,
            SelectionPoint {
                row: 2,
                col: 3,
                right_half: true
            }
        );

        let before = view.selection_point(Point::new(-50.0, -50.0));
        assert_eq!(before, SelectionPoint::new(0, 0));

        let after = view.selection_point(Point::new(5000.0, 5000.0));
        assert_eq!(
            after,
            SelectionPoint {
                row: 23,
                col: 79,
                right_half: true
            }
        );

        // A symbol waits for its turn to be shaped with fallback fonts.
        let symbol = Cell {
            ch: '\u{e0b0}',
            ..Cell::default()
        };
        assert_eq!(view.shaping(&symbol), text::Shaping::Basic);

        // Drawn 10 rows lower, the same pixel is 10 rows higher on the
        // screen, and the space above the first row selects row 0.
        let shifted = TerminalView { shift: 10, ..view };
        let point = Point::new(PADDING + 8.0 * 3.0 + 5.0, PADDING + 18.0 * 12.0 + 1.0);
        assert_eq!(shifted.selection_point(point).row, 2);
        assert_eq!(shifted.origin(2, 3).y, PADDING + 18.0 * 12.0);
        assert_eq!(shifted.selection_point(Point::new(20.0, 30.0)).row, 0);
    }

    #[test]
    fn actions_of_a_block_act_only_where_they_are_drawn() {
        use canvas::Program;
        let mut terminal = woop_term::Terminal::new(TerminalSize::new(10, 60));
        terminal
            .advance(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07x\r\n\x1b]133;D;0\x07");
        let screen = terminal.screen();
        let palette = Palette::default();
        let metrics = Metrics::measure(default_font(), 14.0);
        let cache = canvas::Cache::new();
        let glyphs = crate::glyphs::Glyphs::default();
        let tools = BlockTools(TerminalView {
            screen: &screen,
            palette: &palette,
            metrics,
            keys: keys::KeyContext {
                mode: woop_term::TerminalMode::default(),
                has_selection: false,
                shortcuts: keys::Shortcuts::Windows,
                editor_active: false,
                bindings: std::sync::Arc::default(),
            },
            takes_keys: true,
            cursor_lit: true,
            cache: &cache,
            shift: 0,
            glyphs: &glyphs,
            search: None,
            above: None,
        });
        let at = |width: f32| {
            let bounds = Rectangle::with_size(Size::new(width, 200.0));
            let place = Point::new(width - PADDING - 10.0, PADDING + 4.0);
            (bounds, mouse::Cursor::Available(place))
        };
        let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let moved = Event::Mouse(mouse::Event::CursorMoved {
            position: Point::ORIGIN,
        });
        let (bounds, cursor) = at(600.0);
        // The pointer was there before the output came: nothing is drawn.
        let mut hovered = None;
        assert!(tools.update(&mut hovered, &press, bounds, cursor).is_none());
        drop(tools.update(&mut hovered, &moved, bounds, cursor));
        assert!(hovered.is_some());
        assert!(tools.update(&mut hovered, &press, bounds, cursor).is_some());
        // They would cover the command.
        let (bounds, cursor) = at(250.0);
        let mut hovered = None;
        drop(tools.update(&mut hovered, &moved, bounds, cursor));
        assert!(hovered.is_none());
    }

    #[test]
    fn a_block_cursor_is_hollow_where_typing_does_not_go() {
        let all = [
            CursorShape::Block,
            CursorShape::HollowBlock,
            CursorShape::Underline,
            CursorShape::Beam,
        ];
        for shape in all {
            assert_eq!(drawn_shape(shape, true), shape, "lit, as asked");
        }
        assert_eq!(
            drawn_shape(CursorShape::Block, false),
            CursorShape::HollowBlock
        );
        // A beam or a line asked for by a program stays what it is.
        assert_eq!(drawn_shape(CursorShape::Beam, false), CursorShape::Beam);
        assert_eq!(
            drawn_shape(CursorShape::Underline, false),
            CursorShape::Underline
        );
    }

    #[test]
    fn output_stays_where_it_is_when_the_cursor_is_hidden() {
        let mut terminal = woop_term::Terminal::new(TerminalSize::new(10, 20));
        terminal.advance(b"one\r\n");
        let shown = used_rows(&terminal.screen());
        terminal.advance(b"\x1b[?25l");
        assert_eq!(used_rows(&terminal.screen()), shown);
    }

    #[test]
    fn used_rows_end_at_the_last_text_or_the_cursor() {
        let mut terminal = woop_term::Terminal::new(TerminalSize::new(24, 80));
        assert_eq!(used_rows(&terminal.screen()), 1, "the cursor's row");
        terminal.advance(b"one\r\ntwo\r\nthree");
        assert_eq!(used_rows(&terminal.screen()), 3);
        // The cursor below the text counts too.
        terminal.advance(b"\r\n\r\n");
        assert_eq!(used_rows(&terminal.screen()), 5);
        // A coloured background is used, even without text.
        terminal.advance(b"\x1b[10;1H\x1b[41m \x1b[0m\x1b[3;1H");
        assert_eq!(used_rows(&terminal.screen()), 10);
        // So is an inverse or underlined blank, which is drawn.
        terminal.advance(b"\x1b[12;1H\x1b[7m \x1b[0m\x1b[3;1H");
        assert_eq!(used_rows(&terminal.screen()), 12);
        terminal.advance(b"\x1b[14;1H\x1b[4m \x1b[0m\x1b[3;1H");
        assert_eq!(used_rows(&terminal.screen()), 14);
    }

    #[test]
    fn selecting_blank_rows_below_the_output_moves_nothing() {
        let mut terminal = woop_term::Terminal::new(TerminalSize::new(24, 80));
        terminal.advance(b"one\r\ntwo");
        let before = used_rows(&terminal.screen());
        terminal.start_selection(SelectionKind::Simple, SelectionPoint::new(0, 0));
        terminal.extend_selection(SelectionPoint::new(20, 5));
        assert_eq!(used_rows(&terminal.screen()), before);
    }

    #[test]
    fn the_shift_applies_only_with_the_panel_and_room_to_spare() {
        // 24 rows, 5 used: drawn 19 rows lower.
        assert_eq!(grid_shift(24, 5, true, 0), 19);
        // A completion card of 6 rows is given room above the editor.
        assert_eq!(grid_shift(24, 5, true, 6), 13);
        assert_eq!(grid_shift(24, 20, true, 6), 0);
        // Full screen, full-screen applications, no integration, no snapshot.
        assert_eq!(grid_shift(24, 24, true, 0), 0);
        assert_eq!(grid_shift(24, 5, false, 0), 0);
        assert_eq!(grid_shift(24, 0, true, 0), 0);
    }

    #[test]
    fn clicks_below_the_rows_shown_stay_on_the_last_one_shown() {
        let screen = woop_term::Terminal::new(TerminalSize::new(24, 80)).screen();
        let palette = Palette::default();
        let cache = canvas::Cache::new();
        let view = TerminalView {
            screen: &screen,
            palette: &palette,
            metrics: metrics(),
            keys: keys::KeyContext {
                mode: woop_term::TerminalMode::default(),
                has_selection: false,
                shortcuts: keys::Shortcuts::platform(),
                bindings: std::sync::Arc::default(),
                editor_active: false,
            },
            takes_keys: true,
            cursor_lit: true,
            cache: &cache,
            shift: 10,
            glyphs: &crate::glyphs::Glyphs::default(),
            search: None,
            above: None,
        };
        // Drawn 10 rows lower, rows 14 to 23 are out of view: a drag past
        // the bottom stops at row 13.
        assert_eq!(view.selection_point(Point::new(20.0, 5000.0)).row, 13);
    }
}
