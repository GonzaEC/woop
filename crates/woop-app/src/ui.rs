//! The interface's own look, apart from the terminal's grid (ADR 0035): its
//! typeface and sizes, its surfaces, its icons and the few widgets every
//! part is made of, so that they all share one scale.

use iced::mouse;
use iced::widget::canvas::{self, Path, Stroke, path};
use iced::widget::{button, container, text};
use iced::{Background, Border, Color, Element, Font, Length, Point, Rectangle, Renderer, Theme};

use crate::theme::{self, Palette};

/// Text of the interface.
pub const TEXT: f32 = 13.0;

/// Secondary text: details, hints, shortcuts.
pub const SMALL: f32 = 11.5;

/// Corner radius of what sits in a surface or in the flow: rows, buttons,
/// fields, chips, tags and strips (ADR 0067).
pub const RADIUS: f32 = 8.0;

/// Corner radius of surfaces: panels, cards, menus, the palette and
/// whatever floats over the window (ADR 0067). Only marks smaller than a
/// line of text (keycaps, dots, the scroller) are rounder or squarer.
pub const PANEL_RADIUS: f32 = 12.0;

/// The interface's typeface, bundled with Woop (`fonts/README.md`).
pub const INTER: &[u8] = include_bytes!("../fonts/InterVariable.ttf");

/// The grid's typeface, bundled with Woop (`fonts/README.md`).
pub const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono.ttf");

/// The family name of `JETBRAINS_MONO`.
pub const MONO_FAMILY: &str = "JetBrains Mono";

/// The interface's typeface.
pub const fn font() -> Font {
    Font::with_name("Inter Variable")
}

/// The interface's typeface, for what stands out.
pub const fn strong() -> Font {
    Font {
        weight: iced::font::Weight::Semibold,
        ..font()
    }
}

/// Offers the bundled typefaces to the text engine, before the window opens.
/// Each file holds every weight, but is listed with its regular one only,
/// and any other would be drawn with another typeface: each is listed once
/// more with the weight its text stands out with (semibold in the
/// interface, bold in the grid), which the engine then draws from the same
/// file. Only the first call does it.
pub fn load_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(load_fonts_now);
}

/// What `load_fonts` does once.
fn load_fonts_now() {
    use iced::advanced::graphics::text::{cosmic_text::fontdb, font_system};
    let Ok(mut fonts) = font_system().write() else {
        return;
    };
    let database = fonts.raw().db_mut();
    for (file, weight) in [
        (INTER, fontdb::Weight::SEMIBOLD),
        (JETBRAINS_MONO, fontdb::Weight::BOLD),
    ] {
        let faces = database.load_font_source(fontdb::Source::Binary(std::sync::Arc::new(file)));
        for id in faces {
            let Some(mut face) = database.face(id).cloned() else {
                continue;
            };
            face.weight = weight;
            database.push_face_info(face);
        }
    }
}

/// The window's icon (`installer/make-icon.ps1`): 64 by 64 pixels.
pub fn window_icon() -> Option<iced::window::Icon> {
    const PIXELS: &[u8] = include_bytes!("../icons/woop-64.rgba");
    iced::window::icon::from_rgba(PIXELS.to_vec(), 64, 64).ok()
}

/// The colours of the interface, derived from the theme's.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    /// Text.
    pub text: Color,
    /// Secondary text and icons.
    pub muted: Color,
    /// Behind the sidebar and the title bar.
    pub chrome: Color,
    /// A row under the pointer.
    pub hover: Color,
    /// The chosen row.
    pub chosen: Color,
    /// The terminal's panel.
    pub panel: Color,
    /// A card over the panel: menus, the palette, the command editor.
    pub card: Color,
    /// Hairlines.
    pub line: Color,
    /// What the keyboard acts on.
    pub accent: Color,
    /// Failed.
    pub failure: Color,
    /// Waits for the user.
    pub warning: Color,
}

impl From<&Palette> for Style {
    fn from(palette: &Palette) -> Self {
        let (fg, bg) = (palette.foreground, palette.background);
        let chrome = theme::mix(
            bg,
            Color::BLACK,
            if theme::is_dark(bg) { 0.2 } else { 0.04 },
        );
        Self {
            text: fg,
            muted: theme::faint(fg, bg, theme::Faint::Detail),
            chrome,
            hover: theme::mix(chrome, fg, 0.05),
            chosen: theme::mix(chrome, fg, 0.1),
            panel: bg,
            // Raised towards the light in both kinds of theme.
            card: if theme::is_dark(bg) {
                theme::mix(bg, fg, 0.04)
            } else {
                theme::mix(bg, Color::WHITE, 0.8)
            },
            line: palette.separator,
            accent: palette.cursor,
            failure: palette.failure,
            warning: palette.warning,
        }
    }
}

/// One line of interface text.
pub fn label<'a, M: 'a>(value: impl Into<String>, size: f32, color: Color) -> Element<'a, M> {
    label_in(value, size, color, font())
}

/// One line of interface text that stands out.
pub fn title<'a, M: 'a>(value: impl Into<String>, color: Color) -> Element<'a, M> {
    label_in(value, TEXT, color, strong())
}

/// How far something that opened `elapsed` ago has come in, from 0 to 1:
/// quickly at first, and then slowing down.
pub fn entrance(elapsed: std::time::Duration) -> f32 {
    let done = (elapsed.as_secs_f32() / 0.14).min(1.0);
    1.0 - (1.0 - done).powi(3)
}

/// The name of a page.
pub fn heading<'a, M: 'a>(value: impl Into<String>, color: Color) -> Element<'a, M> {
    label_in(value, 18.0, color, strong())
}

fn label_in<'a, M: 'a>(
    value: impl Into<String>,
    size: f32,
    color: Color,
    font: Font,
) -> Element<'a, M> {
    text(value.into())
        .font(font)
        .size(size)
        .color(color)
        .wrapping(text::Wrapping::None)
        .into()
}

/// A button without a frame, lit under the pointer.
pub fn row_style(
    style: Style,
    chosen: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style + Clone {
    move |_theme, status| button::Style {
        background: if chosen {
            Some(Background::Color(style.chosen))
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(Background::Color(style.hover))
        } else {
            None
        },
        text_color: style.text,
        border: Border {
            radius: RADIUS.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// A square button with an icon, which says what it does under the pointer.
pub fn icon_button<'a, M: Clone + 'a>(
    icon: Icon,
    tip: &'a str,
    style: Style,
    message: M,
) -> Element<'a, M> {
    let button = button(container(icon.view(16.0, style.muted)).center(Length::Fill))
        .on_press(message)
        .padding(0)
        .width(28)
        .height(28)
        .style(row_style(style, false));
    let tip = container(label(tip, SMALL, style.text))
        .padding([3.0, 8.0])
        .style(surface(style.card, style.line, RADIUS));
    iced::widget::tooltip(button, tip, iced::widget::tooltip::Position::Bottom)
        .gap(4)
        .into()
}

/// A small round mark of `color`.
pub fn dot<'a, M: 'a>(color: Color) -> Element<'a, M> {
    container(iced::widget::Space::new().width(7).height(7))
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(color)),
            border: iced::Border {
                radius: 4.0.into(),
                ..iced::Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// A panel or card: a surface with a hairline around it.
pub fn surface(
    background: Color,
    line: Color,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style + Clone {
    move |_theme| container::Style {
        background: Some(Background::Color(background)),
        border: Border {
            color: line,
            width: 1.0,
            radius: radius.into(),
        },
        ..container::Style::default()
    }
}

/// A plain coloured area.
pub fn fill(color: Color) -> impl Fn(&Theme) -> container::Style + Clone {
    move |_theme| container::Style {
        background: Some(Background::Color(color)),
        ..container::Style::default()
    }
}

/// A small button with three dots that opens a menu under itself: it says
/// where on the window it is, which other buttons do not.
pub struct Dots<M> {
    color: Color,
    lit: Color,
    message: fn(u64, Point) -> M,
    index: u64,
}

/// The three dots of row `index`, which send `message` with their place.
pub fn dots<'a, M: 'a>(
    faint: bool,
    style: Style,
    index: u64,
    message: fn(u64, Point) -> M,
) -> Element<'a, M> {
    canvas::Canvas::new(Dots {
        color: if faint {
            theme::mix(style.chrome, style.muted, 0.45)
        } else {
            style.muted
        },
        lit: style.text,
        message,
        index,
    })
    .width(24)
    .height(24)
    .into()
}

impl<M> canvas::Program<M> for Dots<M> {
    type State = (bool, Kept<Color>);

    fn update(
        &self,
        (lit, _): &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let over = cursor.is_over(bounds);
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if over => {
                let place = Point::new(bounds.x, bounds.y + bounds.height);
                let message = (self.message)(self.index, place);
                Some(canvas::Action::publish(message).and_capture())
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if *lit != over => {
                *lit = over;
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        (lit, kept): &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let color = if *lit { self.lit } else { self.color };
        kept.draw(color, renderer, bounds.size(), |frame| {
            for step in [-5.0, 0.0, 5.0] {
                let center = Point::new(bounds.width / 2.0 + step, bounds.height / 2.0);
                frame.fill(&Path::circle(center, 1.4), color);
            }
        })
    }
}

/// A thin scroll bar, without a track.
pub fn scroll_style(
    style: Style,
) -> impl Fn(&Theme, iced::widget::scrollable::Status) -> iced::widget::scrollable::Style + Clone {
    use iced::widget::scrollable::{self, Rail, Scroller};
    move |theme, status| {
        let held = !matches!(status, scrollable::Status::Active { .. });
        let color = theme::mix(style.panel, style.text, if held { 0.3 } else { 0.14 });
        let rail = Rail {
            background: None,
            border: Border::default(),
            scroller: Scroller {
                background: Background::Color(color),
                border: Border {
                    radius: 3.0.into(),
                    ..Border::default()
                },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            ..scrollable::default(theme, status)
        }
    }
}

/// The direction of a list that scrolls down, with its thin bar.
pub fn scroll_down() -> iced::widget::scrollable::Direction {
    let bar = iced::widget::scrollable::Scrollbar::new();
    iced::widget::scrollable::Direction::Vertical(bar.width(6).scroller_width(6).margin(1))
}

/// `text` cut to about `width` pixels of small text, with an ellipsis.
pub fn cut(text: &str, width: f32) -> String {
    // The average width of a character is about half its height.
    let most = (width / (SMALL * 0.5)).max(1.0) as usize;
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().take(most.saturating_sub(1)).collect();
    format!("{}\u{2026}", kept.trim_end())
}

/// What a terminal in which nothing ran yet shows instead of a blank panel:
/// a few things to do, with the shortcuts in effect.
pub fn welcome<'a>(
    style: Style,
    bindings: &crate::bindings::Bindings,
) -> Element<'a, crate::pane::Message> {
    use woop_config::Action;
    let shortcuts = crate::keys::Shortcuts::platform();
    let hints = [
        ("Search every command", Action::CommandPalette),
        ("New terminal", Action::NewTab),
        ("Split to the right", Action::SplitRight),
        ("Search in the output", Action::Search),
        ("Settings", Action::Settings),
    ];
    let lines = hints.into_iter().filter_map(|(name, action)| {
        let shortcut = crate::palette::shortcut(action, shortcuts, bindings)?;
        let name = container(label(name, TEXT, style.muted)).width(Length::Fill);
        Some(
            iced::widget::row![name, label(shortcut, SMALL, style.muted)]
                .align_y(iced::alignment::Vertical::Center)
                .into(),
        )
    });
    let list = iced::widget::column(lines).spacing(9).width(250);
    container(list).center(Length::Fill).into()
}

/// The icons, drawn with lines on a 16 by 16 grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// The sidebar.
    Sidebar,
    /// Searching.
    Search,
    /// Minimize the window.
    Minimize,
    /// Maximize or restore the window.
    Maximize,
    /// Close.
    Close,
    /// Something new.
    Plus,
    /// A terminal.
    Terminal,
    /// An agent.
    Agent,
    /// Copy a command.
    Copy,
    /// Copy an output.
    Output,
    /// Bring a command back.
    Rerun,
    /// Collapse or expand.
    Fold,
    /// A git branch.
    Branch,
    /// Run a command.
    Enter,
    /// The settings.
    Settings,
    /// The previous one.
    Up,
    /// The next one.
    Down,
    /// A directory.
    Folder,
    /// Colours and type: a square shaded by diagonals.
    Theme,
    /// A list of things.
    List,
    /// A keyboard.
    Keyboard,
}

impl Icon {
    /// The icon, `size` pixels wide.
    pub fn view<'a, M: 'a>(self, size: f32, color: Color) -> Element<'a, M> {
        canvas::Canvas::new(Drawing { icon: self, color })
            .width(size)
            .height(size)
            .into()
    }

    /// Draws the icon with its top left corner at `corner`.
    pub fn draw(self, frame: &mut canvas::Frame, corner: Point, size: f32, color: Color) {
        let scale = size / 16.0;
        let stroke = || {
            Stroke::default()
                .with_color(color)
                .with_width(1.3 * scale)
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round)
        };
        let point = |(x, y): (f32, f32)| Point::new(corner.x + x * scale, corner.y + y * scale);
        for line in self.lines() {
            let path = Path::new(|builder: &mut path::Builder| {
                for (index, &to) in line.iter().enumerate() {
                    if index == 0 {
                        builder.move_to(point(to));
                    } else {
                        builder.line_to(point(to));
                    }
                }
            });
            frame.stroke(&path, stroke());
        }
        if self == Self::Search {
            frame.stroke(&Path::circle(point((7.0, 7.0)), 4.3 * scale), stroke());
        }
    }

    /// Its lines: each a list of points joined in order.
    fn lines(self) -> &'static [&'static [(f32, f32)]] {
        match self {
            Self::Sidebar => &[
                &[
                    (2.5, 3.5),
                    (13.5, 3.5),
                    (13.5, 12.5),
                    (2.5, 12.5),
                    (2.5, 3.5),
                ],
                &[(6.5, 3.5), (6.5, 12.5)],
            ],
            Self::Search => &[&[(10.3, 10.3), (13.5, 13.5)]],
            Self::Minimize => &[&[(3.5, 8.5), (12.5, 8.5)]],
            Self::Maximize => &[&[
                (4.0, 4.0),
                (12.0, 4.0),
                (12.0, 12.0),
                (4.0, 12.0),
                (4.0, 4.0),
            ]],
            Self::Close => &[&[(4.0, 4.0), (12.0, 12.0)], &[(12.0, 4.0), (4.0, 12.0)]],
            Self::Plus => &[&[(8.0, 3.5), (8.0, 12.5)], &[(3.5, 8.0), (12.5, 8.0)]],
            Self::Terminal => &[
                &[(3.5, 4.5), (7.0, 8.0), (3.5, 11.5)],
                &[(8.5, 11.5), (12.5, 11.5)],
            ],
            Self::Agent => &[&[
                (8.0, 2.0),
                (9.6, 6.4),
                (14.0, 8.0),
                (9.6, 9.6),
                (8.0, 14.0),
                (6.4, 9.6),
                (2.0, 8.0),
                (6.4, 6.4),
                (8.0, 2.0),
            ]],
            Self::Copy => &[
                &[
                    (5.5, 5.5),
                    (13.0, 5.5),
                    (13.0, 13.0),
                    (5.5, 13.0),
                    (5.5, 5.5),
                ],
                &[(3.0, 10.5), (3.0, 3.0), (10.5, 3.0)],
            ],
            Self::Output => &[
                &[(3.0, 4.5), (13.0, 4.5)],
                &[(3.0, 8.0), (13.0, 8.0)],
                &[(3.0, 11.5), (9.0, 11.5)],
            ],
            Self::Rerun => &[
                &[
                    (12.5, 5.5),
                    (10.5, 3.8),
                    (8.0, 3.2),
                    (5.2, 4.1),
                    (3.5, 6.5),
                    (3.4, 9.4),
                    (5.0, 11.9),
                    (8.0, 12.8),
                    (10.8, 11.9),
                    (12.5, 9.5),
                ],
                &[(12.8, 2.5), (12.5, 5.6), (9.5, 5.4)],
            ],
            Self::Fold => &[
                &[(4.5, 6.5), (8.0, 3.0), (11.5, 6.5)],
                &[(4.5, 9.5), (8.0, 13.0), (11.5, 9.5)],
            ],
            Self::Branch => &[
                &[(5.0, 3.0), (5.0, 13.0)],
                &[
                    (11.0, 3.0),
                    (11.0, 5.5),
                    (9.5, 7.5),
                    (6.5, 8.5),
                    (5.0, 10.0),
                ],
            ],
            Self::Enter => &[
                &[(13.0, 3.5), (13.0, 9.0), (3.5, 9.0)],
                &[(6.8, 5.5), (3.3, 9.0), (6.8, 12.5)],
            ],
            Self::Settings => &[
                &[(2.5, 5.0), (13.5, 5.0)],
                &[(2.5, 11.0), (13.5, 11.0)],
                &[(10.0, 3.0), (10.0, 7.0)],
                &[(6.0, 9.0), (6.0, 13.0)],
            ],
            Self::Up => &[&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)]],
            Self::Down => &[&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]],
            Self::Theme => &[
                &[
                    (2.5, 2.5),
                    (13.5, 2.5),
                    (13.5, 13.5),
                    (2.5, 13.5),
                    (2.5, 2.5),
                ],
                &[(2.5, 13.5), (13.5, 2.5)],
                &[(6.0, 13.5), (13.5, 6.0)],
                &[(9.5, 13.5), (13.5, 9.5)],
            ],
            Self::List => &[
                &[(6.5, 4.5), (13.5, 4.5)],
                &[(6.5, 8.0), (13.5, 8.0)],
                &[(6.5, 11.5), (13.5, 11.5)],
                &[(3.0, 4.5), (3.2, 4.5)],
                &[(3.0, 8.0), (3.2, 8.0)],
                &[(3.0, 11.5), (3.2, 11.5)],
            ],
            Self::Keyboard => &[
                &[
                    (1.5, 4.0),
                    (14.5, 4.0),
                    (14.5, 12.0),
                    (1.5, 12.0),
                    (1.5, 4.0),
                ],
                &[(4.0, 6.8), (4.2, 6.8)],
                &[(7.0, 6.8), (7.2, 6.8)],
                &[(10.0, 6.8), (10.2, 6.8)],
                &[(12.0, 6.8), (12.2, 6.8)],
                &[(5.0, 9.5), (11.0, 9.5)],
            ],
            Self::Folder => &[&[
                (2.5, 12.5),
                (2.5, 4.0),
                (6.5, 4.0),
                (8.0, 5.5),
                (13.5, 5.5),
                (13.5, 12.5),
                (2.5, 12.5),
            ]],
        }
    }
}

struct Drawing {
    icon: Icon,
    color: Color,
}

/// A drawing kept until what it shows changes.
pub struct Kept<K> {
    cache: canvas::Cache,
    of: std::cell::Cell<Option<K>>,
}

impl<K> Default for Kept<K> {
    fn default() -> Self {
        Self {
            cache: canvas::Cache::new(),
            of: std::cell::Cell::new(None),
        }
    }
}

impl<K: Copy + PartialEq> Kept<K> {
    fn draw(
        &self,
        of: K,
        renderer: &Renderer,
        size: iced::Size,
        draw: impl FnOnce(&mut canvas::Frame),
    ) -> Vec<canvas::Geometry> {
        if self.of.replace(Some(of)) != Some(of) {
            self.cache.clear();
        }
        vec![self.cache.draw(renderer, size, draw)]
    }
}

impl<M> canvas::Program<M> for Drawing {
    type State = Kept<(Icon, Color)>;

    fn draw(
        &self,
        kept: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        kept.draw((self.icon, self.color), renderer, bounds.size(), |frame| {
            self.icon
                .draw(frame, Point::ORIGIN, bounds.width, self.color);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_ends_in_an_ellipsis() {
        assert_eq!(cut("git status", 200.0), "git status");
        let cut = cut("git log --oneline --graph --all --decorate", 100.0);
        assert!(
            cut.ends_with('\u{2026}') && cut.chars().count() <= 18,
            "{cut}"
        );
        assert_eq!(super::cut("ññññ", 0.0), "\u{2026}");
    }

    /// How much ink "Hamburg" takes in `font`, and whether every glyph is of
    /// the bundled interface typeface.
    fn ink(font: Font) -> (u64, bool) {
        ink_of(font, "Inter Variable")
    }

    /// How much ink "Hamburg" takes in `font`, and whether every glyph is of
    /// the family `family`.
    fn ink_of(font: Font, family: &str) -> (u64, bool) {
        use iced::advanced::graphics::text::{cosmic_text, font_system, to_attributes};
        let mut fonts = font_system().write().expect("fonts");
        let fonts = fonts.raw();
        let mut swash = cosmic_text::SwashCache::new();
        let mut buffer = cosmic_text::Buffer::new(fonts, cosmic_text::Metrics::new(40.0, 48.0));
        buffer.set_text(
            fonts,
            "Hamburg",
            &to_attributes(font),
            cosmic_text::Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(fonts, false);
        let glyphs: Vec<_> = buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.to_vec())
            .collect();
        let mut total = 0;
        let mut inter = true;
        for glyph in glyphs {
            let face = fonts.db().face(glyph.font_id).expect("a face");
            inter &= face.families.iter().any(|(name, _)| name == family);
            let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
            let image = swash.get_image_uncached(fonts, key).expect("an image");
            total += image
                .data
                .iter()
                .map(|&value| u64::from(value))
                .sum::<u64>();
        }
        (total, inter)
    }

    #[test]
    fn what_stands_out_is_drawn_bolder_with_the_same_typeface() {
        load_fonts();
        let (regular, inter) = ink(font());
        assert!(inter, "the regular weight is another typeface");
        let (strong, inter) = ink(strong());
        assert!(inter, "the strong weight is another typeface");
        assert!(strong * 10 > regular * 11, "{strong} against {regular}");
    }

    #[test]
    fn the_grid_is_drawn_with_the_bundled_monospace_on_every_platform() {
        load_fonts();
        let font = crate::view::default_font();
        let (regular, mono) = ink_of(font, MONO_FAMILY);
        assert!(mono, "the grid's regular weight is another typeface");
        let bold = Font {
            weight: iced::font::Weight::Bold,
            ..font
        };
        let (bold, mono) = ink_of(bold, MONO_FAMILY);
        assert!(mono, "the grid's bold weight is another typeface");
        assert!(bold * 10 > regular * 11, "{bold} against {regular}");
    }

    #[test]
    fn the_window_has_an_icon() {
        assert!(window_icon().is_some());
    }

    #[test]
    fn icons_are_drawn_inside_their_square() {
        for icon in [Icon::Theme, Icon::List, Icon::Keyboard, Icon::Folder] {
            assert!(!icon.lines().is_empty(), "{icon:?}");
            for line in icon.lines() {
                assert!(!line.is_empty(), "{icon:?}");
                for &(x, y) in *line {
                    assert!((0.0..=16.0).contains(&x), "{icon:?}");
                    assert!((0.0..=16.0).contains(&y), "{icon:?}");
                }
            }
        }
    }
}
