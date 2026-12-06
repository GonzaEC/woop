//! The welcome of the first start (ADR 0067): a card over the window that
//! offers the themes and the one shortcut worth knowing, shown once.

use iced::widget::{Space, button, column, container, row};
use iced::{Border, Element, Length, keyboard};
use woop_config::Colors;

use crate::theme::Palette;
use crate::ui::{self, Style};

/// Width of the card.
pub const WIDTH: f32 = 480.0;

/// Room around the content of the card.
const PADDING: f32 = 20.0;

/// Width of the square of a theme, and the ring around it.
const SWATCH: f32 = 30.0;
const RING: f32 = 2.0;

/// Space between two squares.
const GAP: f32 = 6.0;

/// What a key does while the welcome is shown: Enter and Escape close it,
/// the rest does nothing, so that nothing typed reaches a shell unseen.
pub fn closes(key: &keyboard::Key) -> bool {
    matches!(
        key,
        keyboard::Key::Named(keyboard::key::Named::Enter | keyboard::key::Named::Escape)
    )
}

/// The card. `chosen` is the theme in effect, `shortcut` opens the
/// palette, `error` says why the last theme picked was not saved, `pick` is
/// sent with the name of a theme, and `start` closes it.
pub fn view<'a, M: Clone + 'a>(
    style: Style,
    chosen: &str,
    shortcut: Option<String>,
    error: Option<&str>,
    pick: impl Fn(&'static str) -> M,
    start: M,
) -> Element<'a, M> {
    let swatches = Colors::all()
        .map(|(name, colors)| swatch(&Palette::from(&colors), name == chosen, style, pick(name)));
    let swatches = row(swatches).spacing(GAP);
    let mut name: String = chosen.to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let hint = match shortcut {
        Some(shortcut) => format!("{shortcut} finds every command"),
        None => "The palette finds every command".to_owned(),
    };
    let start = button(ui::label("Start", ui::TEXT, style.panel))
        .on_press(start)
        .padding([6.0, 16.0])
        .style(move |_theme, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered | button::Status::Pressed => {
                    crate::theme::mix(style.accent, style.text, 0.15)
                }
                _ => style.accent,
            })),
            text_color: style.panel,
            border: Border {
                radius: ui::RADIUS.into(),
                ..Border::default()
            },
            ..button::Style::default()
        });
    let footer = row![
        container(ui::label(hint, ui::SMALL, style.muted)).width(Length::Fill),
        start
    ]
    .align_y(iced::alignment::Vertical::Center);
    let content = column![
        ui::heading("Welcome to Woop", style.text),
        Space::new().height(4),
        ui::label(
            "Pick a look. You can change it later in the settings.",
            ui::TEXT,
            style.muted
        ),
        Space::new().height(16),
        swatches,
        Space::new().height(8),
        match error {
            Some(error) => ui::label(
                ui::cut(
                    &format!("The theme was not saved: {error}"),
                    WIDTH - 2.0 * PADDING
                ),
                ui::SMALL,
                style.failure
            ),
            None => ui::label(name, ui::SMALL, style.muted),
        },
        Space::new().height(18),
        footer,
    ];
    container(content)
        .padding(PADDING)
        .width(Length::Fixed(WIDTH))
        .style(ui::surface(style.card, style.line, ui::PANEL_RADIUS))
        .into()
}

/// A theme as a small square: its background, with its accent and its text
/// as two bars.
fn swatch<'a, M: Clone + 'a>(
    palette: &Palette,
    chosen: bool,
    style: Style,
    pick: M,
) -> Element<'a, M> {
    let its = Style::from(palette);
    let bar = |width: f32, color| {
        container(Space::new().width(width).height(3)).style(ui::surface(color, color, 2.0))
    };
    let inside = column![bar(10.0, its.accent), bar(16.0, its.text)].spacing(3);
    let square = container(inside)
        .padding([7.0, 5.0])
        .width(Length::Fixed(SWATCH))
        .height(Length::Fixed(26.0))
        .style(ui::surface(its.panel, its.line, ui::RADIUS - 2.0));
    button(square)
        .on_press(pick)
        .padding(RING)
        .style(move |_theme, status| button::Style {
            border: Border {
                color: if chosen {
                    style.accent
                } else if matches!(status, button::Status::Hovered) {
                    style.line
                } else {
                    iced::Color::TRANSPARENT
                },
                width: RING,
                radius: ui::RADIUS.into(),
            },
            ..button::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_fits_in_one_row() {
        let themes = woop_config::THEMES.len() as f32;
        let row = themes * (SWATCH + 2.0 * RING) + (themes - 1.0) * GAP;
        assert!(row <= WIDTH - 2.0 * PADDING, "{row}");
    }

    #[test]
    fn only_enter_and_escape_close_it() {
        use keyboard::key::Named;
        assert!(closes(&keyboard::Key::Named(Named::Enter)));
        assert!(closes(&keyboard::Key::Named(Named::Escape)));
        assert!(!closes(&keyboard::Key::Character("a".into())));
        assert!(!closes(&keyboard::Key::Named(Named::Tab)));
    }
}
