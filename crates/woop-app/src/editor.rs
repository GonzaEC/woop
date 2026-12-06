//! The command editor's panel under the grid (ADR 0016).

use iced::widget::text_editor::{self, Binding, Content, KeyPress, Status};
use iced::widget::{Id, Space, button, column, container, mouse_area, operation, row, text};
use iced::{Background, Border, Element, Length, Padding, Task, alignment};

use crate::completion::{self, Kind, List};
use crate::gate::Status as GateStatus;
use crate::keys::{self, EditorContext, EditorKey, KeyContext};
use crate::pane::Message;
use crate::pane::PaneId;
use crate::syntax;
use crate::theme::{self, Palette};
use crate::ui::{self, Icon, Style};
use crate::view::Metrics;

/// Most lines of text the panel grows to; longer text scrolls inside it.
const MAX_LINES: usize = 8;

/// Space around the text inside the panel, in logical pixels.
const PADDING: f32 = 8.0;

/// Space around the panel's card.
const MARGIN: f32 = 6.0;

/// Height of the line under the text.
const FOOTER: f32 = 30.0;

/// What the panel shows.
pub struct Panel<'a> {
    /// The pane the editor belongs to.
    pub id: PaneId,
    /// The editor's text.
    pub content: &'a Content,
    /// Whether the editor takes the keys, and what it shows otherwise.
    pub status: GateStatus,
    /// The pane has the keyboard focus; the editors of other panes are
    /// shown but take no keys.
    pub takes_keys: bool,
    /// Lines of text the panel has room for.
    pub lines: usize,
    /// How keys are interpreted on the grid.
    pub keys: KeyContext,
    /// A message to show over the editor, if any.
    pub notice: Option<&'a str>,
    /// Colours.
    pub palette: &'a Palette,
    /// Font and cell size of the grid, shared by the editor.
    pub metrics: Metrics,
    /// The completion list is open, so its keys go to it.
    pub completing: bool,
    /// The directory the shell reported, as it may be drawn.
    pub directory: Option<String>,
    /// The git branch there, as it may be drawn.
    pub branch: Option<String>,
    /// How the command is coloured.
    pub colors: Option<syntax::Settings>,
    /// What is suggested after the line, and the columns before it.
    pub suggestion: Option<(usize, String)>,
    /// How the pane's last command ended, if the shell said.
    pub last: Option<Ended>,
}

/// How a command ended, as the editor's footer shows it (ADR 0064).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// It ended with exit code 0.
    pub passed: bool,
    /// Its exit code if it failed, and how long it ran.
    pub label: String,
}

/// How a command that ended with `exit_code` after `duration` is shown:
/// nothing when the shell did not report how it ended.
pub fn ended(exit_code: Option<i32>, duration: Option<std::time::Duration>) -> Option<Ended> {
    let code = exit_code?;
    let time = duration.map(crate::view::format_duration);
    let label = match (code, time) {
        (0, Some(time)) => time,
        (0, None) => "Done".to_owned(),
        (code, Some(time)) => format!("Exit {code} · {time}"),
        (code, None) => format!("Exit {code}"),
    };
    Some(Ended {
        passed: code == 0,
        label,
    })
}

/// Room left of the text for the prompt's mark: two cells.
pub fn mark_width(metrics: Metrics) -> f32 {
    2.0 * metrics.cell_width
}

/// Most entries of the completion list shown at once.
const LIST_ROWS: usize = 8;

/// Grid rows the completion card covers, for the grid to make room for it
/// above the editor (ADR 0029): its entries and key hint, each a row of
/// text with a little padding, and the card's own padding and border.
pub fn card_rows(list: &List, metrics: Metrics) -> usize {
    let entries = list.candidates.len().min(LIST_ROWS) + 1;
    let height = entries as f32 * (metrics.cell_height + 2.0) + 8.0 + 2.0 + 4.0;
    (height / metrics.cell_height.max(1.0)).ceil() as usize
}

/// Cells of the grid a label takes.
fn label_cells_of(label: &str) -> usize {
    label.chars().map(completion::cells).sum()
}

/// A label as the completion card shows it: cut to `max` cells, with an
/// ellipsis when cut, so two long names that differ at the end do not look
/// the same without a sign.
fn shown_label(label: &str, max: usize) -> std::borrow::Cow<'_, str> {
    let mut used = 0;
    let mut fits = 0;
    for (index, ch) in label.char_indices() {
        used += completion::cells(ch);
        if used > max {
            return format!("{}\u{2026}", &label[..fits]).into();
        }
        if used < max {
            fits = index + ch.len_utf8();
        }
    }
    label.into()
}

/// Builds the completion list, drawn over the bottom of the grid (ADR
/// 0023). Clicking an entry inserts it.
pub fn completion_list<'a>(
    list: &'a List,
    palette: &'a Palette,
    metrics: Metrics,
) -> Element<'a, Message> {
    /// Widest label column, in cells; longer labels are cut.
    const MAX_LABEL_CELLS: usize = 40;
    let first = list.first_shown(LIST_ROWS);
    let (foreground, background) = (palette.foreground, palette.background);
    let muted = theme::dim(foreground, background);
    // A card on a raised surface, like the command palette (ADR 0027).
    let surface = theme::raised(background, foreground);
    let (selection, accent, border) = (palette.selection, palette.cursor, palette.separator);
    let shown = || {
        list.candidates
            .iter()
            .enumerate()
            .skip(first)
            .take(LIST_ROWS)
    };
    // Descriptions line up in their own column after the widest label;
    // longer labels end in an ellipsis, so a cut is visible.
    let label_cells = shown()
        .map(|(_, candidate)| label_cells_of(&candidate.label))
        .max()
        .unwrap_or(0)
        .min(MAX_LABEL_CELLS);
    let label_width = label_cells as f32 * metrics.cell_width;
    let small = |value: std::borrow::Cow<'a, str>, color| {
        text(value)
            .font(metrics.font)
            .size(metrics.font_size)
            .color(color)
            .wrapping(text::Wrapping::None)
    };
    // Names of files and what their specifications say (ADR 0034).
    let drawable = |text: &str| -> std::borrow::Cow<'a, str> {
        crate::glyphs::drawable_text(text, metrics.font).into()
    };
    let rows = shown().map(|(index, candidate)| {
        let kind = match candidate.kind {
            Kind::Directory => "dir",
            Kind::File => "file",
            Kind::History => "hist",
            Kind::Subcommand => "cmd",
            Kind::Option => "opt",
            Kind::Value => "val",
        };
        let chosen = index == list.selected;
        let line = row![
            container(small(kind.into(), muted)).width(Length::Fixed(4.0 * metrics.cell_width)),
            container(small(
                drawable(&shown_label(&candidate.label, MAX_LABEL_CELLS)),
                foreground
            ))
            .width(Length::Fixed(label_width))
            .clip(true),
            small(drawable(&candidate.description), muted),
        ]
        .spacing(metrics.cell_width * 2.0);
        // The chosen entry is marked by an accent edge.
        let edge = container(Space::new())
            .width(2)
            .height(Length::Fixed(metrics.cell_height + 2.0))
            .style(move |_theme| container::Style {
                background: Some(Background::Color(if chosen { accent } else { surface })),
                ..container::Style::default()
            });
        let entry = container(line)
            .padding(Padding::from([1.0, PADDING]))
            .width(Length::Fill)
            .clip(true)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(if chosen { selection } else { surface })),
                ..container::Style::default()
            });
        mouse_area(row![edge, entry])
            .on_press(Message::CompletionClicked(index))
            .into()
    });
    let hint = row![
        small(
            format!("{}/{}", list.selected + 1, list.candidates.len()).into(),
            muted
        )
        .width(Length::Fill),
        small(
            "\u{2191}\u{2193} Tab choose · Enter insert · Esc close".into(),
            muted
        ),
    ];
    let entries = column(rows).push(container(hint).padding(Padding::from([1.0, PADDING + 2.0])));
    container(entries)
        .width(Length::Fill)
        .padding(Padding::from([4.0, 0.0]))
        .clip(true)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(surface)),
            border: Border {
                color: border,
                width: 1.0,
                radius: ui::RADIUS.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// Most text the editor holds, in bytes. Laying out text costs time on
/// every key, so very large pastes go to the shell instead (measured with
/// one line: 26 ms per key at 64 KiB, over half a second at 1 MiB).
const MAX_TEXT_BYTES: usize = 64 * 1024;

/// Longest line the editor holds, in bytes: a line is laid out again as a
/// whole on every change within it.
const MAX_LINE_BYTES: usize = 4 * 1024;

/// The room the panel has for text.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// In pixels.
    width: f32,
    metrics: Metrics,
}

impl Room {
    /// In the panel of a pane `width` pixels wide. Before it was laid out,
    /// as wide as a grid of `columns` is.
    pub fn new(width: f32, columns: u16, metrics: Metrics) -> Self {
        let width = if width > 0.0 {
            width
        } else {
            f32::from(columns) * metrics.cell_width + 2.0 * crate::view::PADDING
        };
        let around = 2.0 * (MARGIN + 6.0 + PADDING) + mark_width(metrics);
        Self {
            width: (width - around).max(metrics.cell_width),
            metrics,
        }
    }

    /// The byte each row of `line` starts at once it is wrapped. The widget
    /// does not say it, so the text engine is asked as it does. A line that
    /// surely fits is not laid out.
    fn row_starts(self, line: &str) -> Vec<usize> {
        let cells: usize = line.chars().map(completion::cells).sum();
        // A tab takes several cells.
        let plain = line.bytes().all(|byte| matches!(byte, b' '..=b'~'));
        if plain && cells as f32 * self.metrics.cell_width < self.width {
            return vec![0];
        }
        // Laying a long line out is the costly part, and the same line is
        // asked about more than once for one key: the last few are kept.
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            line.hash(&mut hasher);
            (
                hasher.finish(),
                line.len(),
                self.width.to_bits(),
                self.metrics.font_size.to_bits(),
                self.metrics.cell_height.to_bits(),
            )
        };
        if let Some(starts) = LAID_OUT.with_borrow(|kept| {
            kept.iter()
                .find(|(kept, _)| *kept == key)
                .map(|(_, starts)| starts.clone())
        }) {
            return starts;
        }
        let starts = self.lay_out(line);
        LAID_OUT.with_borrow_mut(|kept| {
            if kept.len() == LAID_OUT_KEPT {
                kept.remove(0);
            }
            kept.push((key, starts.clone()));
        });
        starts
    }

    /// The byte each row of `line` starts at, from the text engine.
    fn lay_out(self, line: &str) -> Vec<usize> {
        use iced::advanced::graphics::text::{self as graphics, cosmic_text};
        let Ok(mut fonts) = graphics::font_system().write() else {
            return vec![0];
        };
        let fonts = fonts.raw();
        let Metrics {
            font,
            font_size,
            cell_height,
            ..
        } = self.metrics;
        let metrics = cosmic_text::Metrics::new(font_size, cell_height);
        let mut buffer = cosmic_text::Buffer::new(fonts, metrics);
        buffer.set_wrap(fonts, cosmic_text::Wrap::WordOrGlyph);
        buffer.set_size(fonts, Some(self.width), None);
        let attributes = graphics::to_attributes(font);
        buffer.set_text(
            fonts,
            line,
            &attributes,
            cosmic_text::Shaping::Advanced,
            None,
        );
        let starts: Vec<usize> = buffer
            .line_layout(fonts, 0)
            .unwrap_or_default()
            .iter()
            .filter_map(|row| row.glyphs.iter().map(|glyph| glyph.start).min())
            .collect();
        if starts.is_empty() { vec![0] } else { starts }
    }
}

/// How many laid-out lines are kept: the lines the panel shows, and one.
const LAID_OUT_KEPT: usize = MAX_LINES + 1;

/// A line, as its hash, length, width and font, and where its rows start.
type LaidOut = ((u64, usize, u32, u32, u32), Vec<usize>);

thread_local! {
    /// The lines laid out last (`Room::row_starts`).
    static LAID_OUT: std::cell::RefCell<Vec<LaidOut>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Rows of text the panel needs for `content`, within its limits.
pub fn lines_for(content: &Content, room: Room) -> usize {
    let mut rows = 0;
    for line in content.lines().take(MAX_LINES) {
        rows += room.row_starts(&line.text).len();
        if rows >= MAX_LINES {
            break;
        }
    }
    rows.clamp(1, MAX_LINES)
}

/// Whether pasting `text` keeps the editor within its limits.
pub fn fits(content: &Content, text: &str) -> bool {
    fits_text(&content.text(), text)
}

/// Whether the editor can hold `text` on its own.
pub fn holds(text: &str) -> bool {
    fits_text("", text)
}

fn fits_text(current: &str, pasted: &str) -> bool {
    let longest = |text: &str| text.lines().map(str::len).max().unwrap_or(0);
    current.len() + pasted.len() <= MAX_TEXT_BYTES
        && longest(current) + longest(pasted) <= MAX_LINE_BYTES
}

/// Replaces bytes `start..end` of line `line` with `text`. Returns whether
/// it did: a place worked out for other text is refused, since a cursor
/// outside the line or inside a character cannot be drawn.
pub fn replace(content: &mut Content, line: usize, start: usize, end: usize, text: &str) -> bool {
    use text_editor::{Action, Cursor, Edit, Position};
    let there = content.line(line).is_some_and(|line| {
        let text = &line.text;
        start <= end && text.is_char_boundary(start) && text.is_char_boundary(end)
    });
    if !there {
        return false;
    }
    content.move_to(Cursor {
        position: Position { line, column: end },
        selection: (start != end).then_some(Position {
            line,
            column: start,
        }),
    });
    content.perform(Action::Edit(Edit::Paste(std::sync::Arc::new(
        text.to_owned(),
    ))));
    true
}

/// The widget id of a pane's editor.
fn editor_id(pane: PaneId) -> Id {
    Id::from(format!("woop-command-editor-{pane}"))
}

/// Gives the keyboard focus to a pane's editor.
pub fn focus(pane: PaneId) -> Task<Message> {
    operation::focus(editor_id(pane))
}

/// Builds the panel. While a command runs, the editor is shown disabled.
pub fn panel(panel: Panel<'_>) -> Element<'_, Message> {
    let Panel {
        id,
        content,
        status,
        takes_keys,
        lines,
        keys,
        notice,
        palette,
        metrics,
        completing,
        directory,
        branch,
        colors,
        suggestion,
        last,
    } = panel;
    let active = takes_keys && matches!(status, GateStatus::Active | GateStatus::Confirm);
    let context = context(content, None, keys, completing);
    let height = lines as f32 * metrics.cell_height + 2.0 * PADDING;
    let style = Style::from(palette);
    let (selection, foreground, muted) = (palette.selection, style.text, style.muted);
    let placeholder = match status {
        GateStatus::Active | GateStatus::Confirm => "Type a command",
        GateStatus::ShellLine => "Editing in the shell's own line until the next prompt",
        GateStatus::Running => "Running…",
    };

    let editor = iced::widget::text_editor(content)
        .id(editor_id(id))
        .placeholder(placeholder)
        .font(metrics.font)
        .size(metrics.font_size)
        .line_height(text::LineHeight::Absolute(metrics.cell_height.into()))
        .padding(Padding {
            left: PADDING + mark_width(metrics),
            ..Padding::new(PADDING)
        })
        .height(Length::Fixed(height))
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(move |_theme, status| text_editor::Style {
            background: Background::Color(style.card),
            border: Border::default(),
            placeholder: muted,
            value: if matches!(status, Status::Disabled) {
                muted
            } else {
                foreground
            },
            selection,
        });
    let editor = if active {
        editor
            .on_action(Message::EditorAction)
            .key_binding(move |press| binding(press, context.clone()))
    } else {
        editor
    };
    let editor: Element<'_, Message> = match colors {
        // Always the same widget, active or not, so it keeps the focus.
        Some(colors) => editor
            .highlight_with::<syntax::Colors>(colors, syntax::format)
            .into(),
        _ => editor.into(),
    };
    // Before the text, the prompt's mark: of the accent while the keyboard
    // is here (ADR 0064).
    let mark = text("\u{276F}")
        .font(metrics.font)
        .size(metrics.font_size)
        .line_height(text::LineHeight::Absolute(metrics.cell_height.into()))
        .shaping(text::Shaping::Advanced)
        .color(if active { style.accent } else { style.muted });
    let mut editor = iced::widget::stack![
        editor,
        container(mark).padding(Padding {
            top: PADDING,
            left: PADDING,
            ..Padding::ZERO
        })
    ];
    // After the text, on the editor's first line.
    let suggestion_shown = suggestion.is_some();
    if let Some((columns, rest)) = suggestion {
        let ghost = text(rest)
            .font(metrics.font)
            .size(metrics.font_size)
            .line_height(text::LineHeight::Absolute(metrics.cell_height.into()))
            .color(theme::faint(
                style.text,
                style.card,
                theme::Faint::Suggestion,
            ))
            .wrapping(text::Wrapping::None);
        editor = editor.push(container(ghost).padding(Padding {
            top: PADDING,
            left: PADDING + mark_width(metrics) + columns as f32 * metrics.cell_width,
            ..Padding::ZERO
        }));
    }
    let message = match (status, notice) {
        (GateStatus::Confirm, _) => {
            Some("The prompt changed while you typed: press Enter again to run")
        }
        (_, notice) => notice,
    };
    // Under the text: where the command will run, which can be changed by
    // clicking it, a message if any, and the button that runs the command
    // (ADR 0035).
    let chip = |icon: Icon, name: String| {
        row![
            icon.view(14.0, style.muted),
            ui::label(name, ui::SMALL, style.muted)
        ]
        .spacing(6)
        .align_y(alignment::Vertical::Center)
    };
    let mut footer = row![].spacing(4).align_y(alignment::Vertical::Center);
    if let Some(directory) = directory {
        footer = footer.push(
            button(chip(Icon::Folder, directory))
                .on_press_maybe(active.then_some(Message::PickFolder))
                .padding([3.0, 6.0])
                .style(ui::row_style(style, false)),
        );
    }
    if let Some(branch) = branch {
        footer = footer.push(container(chip(Icon::Branch, branch)).padding([3.0, 6.0]));
    }
    // How the last command ended (ADR 0064).
    if let Some(last) = last {
        let color = if last.passed {
            palette.success
        } else {
            style.failure
        };
        footer = footer.push(
            container(
                row![ui::dot(color), ui::label(last.label, ui::SMALL, color)]
                    .spacing(6)
                    .align_y(alignment::Vertical::Center),
            )
            .padding([3.0, 6.0]),
        );
    }
    // A message, or else what the keys do now.
    let message = match message {
        Some(message) => ui::label(message, ui::SMALL, style.warning),
        None if active && suggestion_shown => ui::label("\u{2192} accepts", ui::SMALL, style.muted),
        None if active => ui::label("Shift+Enter: new line", ui::SMALL, style.muted),
        None => ui::label("", ui::SMALL, style.muted),
    };
    let ready = active && !content.is_empty();
    let (fill, ink) = if ready {
        (style.text, style.card)
    } else {
        (crate::theme::mix(style.card, style.text, 0.08), style.muted)
    };
    let run = button(container(Icon::Enter.view(15.0, ink)).center(Length::Fill))
        .on_press_maybe(ready.then_some(Message::RunClicked))
        .width(26)
        .height(26)
        .padding(0)
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                radius: ui::RADIUS.into(),
                ..Border::default()
            },
            ..iced::widget::button::Style::default()
        });
    let footer = container(
        footer
            .push(Space::new().width(Length::Fill))
            .push(message)
            .push(Space::new().width(8))
            .push(run),
    )
    .height(Length::Fixed(FOOTER))
    .padding(Padding::from([0.0, 2.0]))
    .clip(true);
    // The line around it, of the accent, says the keyboard is here.
    let line = if active {
        iced::Color {
            a: 0.55,
            ..style.accent
        }
    } else {
        style.line
    };
    let card = container(column![editor, footer])
        .width(Length::Fill)
        .padding(Padding::from([4.0, 6.0]))
        .style(ui::surface(style.card, line, ui::PANEL_RADIUS));
    let panel = container(card).padding(MARGIN);
    // Any click on the panel, also outside the text, keeps the keyboard on
    // the editor. A right click pastes, as on the grid: into the editor
    // while it is active, into the shell otherwise.
    mouse_area(panel)
        .on_press(Message::FocusEditor)
        .on_right_press(Message::PasteClicked)
        .into()
}

/// The editor's state needed to interpret a key press.
pub fn context(
    content: &Content,
    room: Option<Room>,
    keys: KeyContext,
    completing: bool,
) -> EditorContext {
    let cursor = content.cursor();
    let position = cursor.position;
    let starts = content
        .line(position.line)
        .map(|line| room.map_or_else(|| vec![0], |room| room.row_starts(&line.text)))
        .unwrap_or_default();
    // The second row starts, and the last one ends.
    let past_first = starts.get(1).is_some_and(|&start| position.column >= start);
    let before_last = starts.last().is_some_and(|&start| position.column < start);
    EditorContext {
        keys,
        has_selection: cursor.selection.is_some(),
        is_empty: content.is_empty(),
        on_first_line: position.line == 0 && !past_first,
        on_last_line: position.line + 1 >= content.line_count() && !before_last,
        completing,
    }
}

/// Passes key presses on to the application, which decides what they mean
/// with the state it has when it handles them: a key typed just after Enter
/// may arrive once the editor is no longer active, and must then go to the
/// shell like any key on the grid. Keys left to the grid's own shortcuts
/// are not taken.
fn binding(press: KeyPress, context: EditorContext) -> Option<Binding<Message>> {
    let key = keys::editor_key(&press.key, press.modifiers, press.text.as_deref(), context);
    (key != EditorKey::Ignore).then_some(Binding::Custom(Message::EditorPress(press)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows the text engine gives `line` in a widget this wide.
    #[cfg(windows)]
    fn real_rows(line: &str, width: f32, metrics: Metrics) -> usize {
        use iced::advanced::text::{self, Paragraph, Text};
        type Real = <iced::Renderer as text::Renderer>::Paragraph;
        let paragraph = Real::with_text(Text {
            content: line,
            bounds: iced::Size::new(width, f32::INFINITY),
            size: metrics.font_size.into(),
            line_height: text::LineHeight::Absolute(metrics.cell_height.into()),
            font: metrics.font,
            align_x: text::Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::WordOrGlyph,
        });
        (paragraph.min_bounds().height / metrics.cell_height).round() as usize
    }

    #[cfg(windows)]
    #[test]
    fn rows_are_those_of_the_text_engine() {
        let metrics = Metrics::measure(crate::view::default_font(), 14.0);
        let words = [
            "git",
            "commit",
            "--message=x",
            "a\tb",
            "path/to/file.rs",
            "'two words'",
        ];
        for width in [120.0, 260.0, 480.0, 480.5, 1000.0, 1005.0_f32] {
            let columns = metrics.grid_size(iced::Size::new(width, 100.0)).cols;
            let room = Room::new(width, columns, metrics);
            // The panel's margin, its card's padding, the editor's own and the
            // prompt's mark.
            let real = |line: &str| real_rows(line, width - 40.0 - mark_width(metrics), metrics);
            for seed in 0..200_usize {
                let line: Vec<&str> = (0..1 + seed % 14)
                    .map(|index| words[(seed * 7 + index * 5 + seed / 3) % words.len()])
                    .collect();
                let line = line.join(if seed % 5 == 0 { "  " } else { " " });
                assert_eq!(
                    room.row_starts(&line).len(),
                    real(&line),
                    "{width} {line:?}"
                );
            }
            for length in 1..260 {
                let line = "x".repeat(length);
                assert_eq!(
                    room.row_starts(&line).len(),
                    real(&line),
                    "{width} {length}"
                );
            }
            let tabs = "\t".repeat(30);
            assert_eq!(room.row_starts(&tabs).len(), real(&tabs), "{width} tabs");
        }
    }

    #[test]
    fn the_footer_says_how_the_last_command_ended() {
        use std::time::Duration;
        let shown = |code, millis: Option<u64>| {
            ended(code, millis.map(Duration::from_millis)).map(|ended| (ended.passed, ended.label))
        };
        assert_eq!(shown(None, Some(4_230)), None, "the shell did not say");
        assert_eq!(shown(Some(0), Some(4_230)), Some((true, "4.2 s".into())));
        assert_eq!(shown(Some(0), None), Some((true, "Done".into())));
        assert_eq!(
            shown(Some(2), Some(850)),
            Some((false, "Exit 2 · 850 ms".into()))
        );
        assert_eq!(shown(Some(-1), None), Some((false, "Exit -1".into())));
    }

    #[test]
    fn a_pane_that_was_not_laid_out_is_as_wide_as_its_grid() {
        let metrics = Metrics::measure(crate::view::default_font(), 14.0);
        let width = 80.0 * metrics.cell_width + 2.0 * crate::view::PADDING;
        let room = Room::new(0.0, 80, metrics);
        assert_eq!(room.width, Room::new(width, 80, metrics).width);
        assert!(Room::new(5.0, 1, metrics).width > 0.0);
    }

    #[test]
    fn up_and_down_move_inside_a_wrapped_line_first() {
        let metrics = Metrics::measure(crate::view::default_font(), 14.0);
        let room = Room {
            width: 5.5 * metrics.cell_width,
            metrics,
        };
        assert_eq!(room.row_starts("abcde"), [0]);
        assert_eq!(room.row_starts("abcdefghijkl"), [0, 5, 10]);
        // Asked again, and in another width: what was kept answers only for
        // the same line in the same room.
        assert_eq!(room.row_starts("abcdefghijkl"), [0, 5, 10]);
        let wider = Room {
            width: 6.5 * metrics.cell_width,
            metrics,
        };
        assert_eq!(wider.row_starts("abcdefghijkl"), [0, 6]);
        assert_eq!(room.row_starts("ab cdefg"), [0, 3]);
        assert_eq!(room.row_starts(""), [0]);
        let keys = KeyContext {
            mode: woop_term::TerminalMode::default(),
            has_selection: false,
            shortcuts: keys::Shortcuts::Windows,
            editor_active: true,
            bindings: std::sync::Arc::default(),
        };
        let at = |column: usize| {
            let mut content = Content::with_text("abcdefghijkl");
            content.move_to(text_editor::Cursor {
                position: text_editor::Position { line: 0, column },
                selection: None,
            });
            let context = context(&content, Some(room), keys.clone(), false);
            (context.on_first_line, context.on_last_line)
        };
        assert_eq!(at(2), (true, false));
        assert_eq!(at(7), (false, false));
        assert_eq!(at(12), (false, true));
        assert_eq!(lines_for(&Content::with_text("abcdefghijkl"), room), 3);
        assert_eq!(lines_for(&Content::with_text("a\nbcdefgh"), room), 3);
        assert_eq!(
            lines_for(&Content::with_text(&"x".repeat(900)), room),
            MAX_LINES
        );
    }

    #[test]
    fn labels_are_cut_by_what_they_take_on_the_grid() {
        assert_eq!(label_cells_of("a日b"), 4);
        assert_eq!(shown_label("abcd", 4), "abcd");
        assert_eq!(shown_label("abcde", 4), "abc…");
        assert_eq!(shown_label("日本語", 6), "日本語");
        assert_eq!(shown_label("日本語", 5), "日本…");
        assert_eq!(shown_label("日本語", 4), "日…");
    }

    #[test]
    fn a_place_outside_the_text_is_never_replaced() {
        let mut content = Content::with_text("añb");
        // Beyond the line, inside a character, and on a line that is gone.
        for (line, start, end) in [(0, 3, 6), (0, 2, 4), (0, 0, 2), (1, 0, 0), (0, 3, 1)] {
            assert!(!replace(&mut content, line, start, end, "x"));
            assert_eq!(content.text().trim_end(), "añb");
        }
        assert!(replace(&mut content, 0, 1, 3, "n"));
        assert_eq!(content.text().trim_end(), "anb");
        let mut empty = Content::new();
        assert!(!replace(&mut empty, 0, 3, 6, "status"));
        assert!(replace(&mut empty, 0, 0, 0, "status"));
    }

    #[test]
    fn long_labels_end_in_an_ellipsis() {
        assert_eq!(shown_label("short", 10), "short");
        assert_eq!(shown_label("exactly-10", 10), "exactly-10");
        assert_eq!(
            shown_label("report-2026-final-a.txt", 10),
            "report-20\u{2026}"
        );
        // Cut at characters, not bytes.
        assert_eq!(
            shown_label("ñandúñandú!", 5),
            "ñandú".chars().take(4).collect::<String>() + "\u{2026}"
        );
    }

    #[test]
    fn the_card_takes_rows_for_its_entries_and_hint() {
        let metrics = Metrics {
            font: iced::Font::MONOSPACE,
            font_size: 14.0,
            cell_width: 8.0,
            cell_height: 18.0,
        };
        let list = |count: usize| List {
            candidates: vec![
                crate::completion::Candidate {
                    kind: Kind::File,
                    label: String::new(),
                    description: String::new(),
                    stem: String::new(),
                    text: String::new(),
                    span: crate::completion::Span::All,
                };
                count
            ],
            ..List::default()
        };
        // Two entries and the hint: 3 * 20 + 14 = 74 pixels, 5 rows.
        assert_eq!(card_rows(&list(2), metrics), 5);
        // Only 8 entries are shown, however many there are.
        assert_eq!(card_rows(&list(50), metrics), card_rows(&list(8), metrics));
    }

    #[test]
    fn pastes_within_the_limits_fit() {
        assert!(fits_text("", "git status"));
        assert!(fits_text("echo ", &"x".repeat(MAX_LINE_BYTES - 5)));
        let lines = "y".repeat(1000) + "\n";
        assert!(fits_text("", &lines.repeat(60)), "many short lines");
    }

    #[test]
    fn very_long_text_or_lines_do_not_fit() {
        // A minified file or base64: one huge line.
        assert!(!fits_text("", &"x".repeat(MAX_LINE_BYTES + 1)));
        assert!(!fits_text("echo ", &"x".repeat(MAX_LINE_BYTES)));
        let lines = "y".repeat(100) + "\n";
        assert!(!fits_text("", &lines.repeat(MAX_TEXT_BYTES / 100)));
    }
}
