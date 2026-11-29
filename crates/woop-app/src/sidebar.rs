//! The sessions sidebar (ADR 0030): every tab as a session, with its name
//! and status, in place of a strip of tabs. Agent sessions are drawn as
//! cards above the terminals once they exist (milestone 8).

use iced::widget::{Space, button, column, container, row, text};
use iced::{Background, Border, Element, Length, Padding};

use crate::Message;
use crate::theme::{self, Palette};
use crate::view::Metrics;

/// Width of the sidebar, in logical pixels.
pub const WIDTH: f32 = 250.0;

/// What a session is doing, as the sidebar shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Nothing running; the last command, if any, succeeded.
    Idle,
    /// A command is running.
    Running,
    /// The last command failed with this exit code.
    Failed(i32),
}

impl Status {
    /// The short text shown after the session's name.
    pub fn label(self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Running => "running".to_owned(),
            Self::Failed(code) => format!("exit {code}"),
        }
    }
}

/// One session in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Index of its tab.
    pub index: usize,
    /// Its name.
    pub name: String,
    /// What it is doing.
    pub status: Status,
    /// It is the session shown.
    pub active: bool,
}

/// The name of a session: the directory its shell reported, or else the
/// title its program set (the last part of a path), or else `Terminal`.
pub fn session_name(directory: Option<&str>, title: Option<&str>) -> String {
    let last = |text: &str| {
        text.trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    };
    directory
        .and_then(last)
        .or_else(|| title.and_then(last))
        .unwrap_or_else(|| "Terminal".to_owned())
}

/// Builds the sidebar for `entries`.
pub fn view<'a>(entries: &[Entry], palette: &Palette, metrics: Metrics) -> Element<'a, Message> {
    let (foreground, background) = (palette.foreground, palette.background);
    let surface = theme::raised(background, foreground);
    let hover = theme::raised(surface, foreground);
    let muted = theme::dim(foreground, background);
    let (accent, selection, failure, border) = (
        palette.cursor,
        palette.selection,
        palette.failure,
        palette.separator,
    );
    let small = |value: String, color| {
        text(value)
            .font(metrics.font)
            .size(metrics.font_size)
            .color(color)
            .wrapping(text::Wrapping::None)
    };
    let heading = |title: &str| {
        container(small(title.to_owned(), muted)).padding(Padding {
            top: 10.0,
            bottom: 2.0,
            left: 12.0,
            right: 12.0,
        })
    };

    let sessions = entries.iter().map(|entry| {
        let dot_color = match entry.status {
            Status::Running => accent,
            Status::Failed(_) => failure,
            Status::Idle => theme::raised(hover, foreground),
        };
        let dot = container(Space::new())
            .width(8)
            .height(8)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(dot_color)),
                border: Border {
                    radius: 4.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });
        let line = row![
            container(dot).padding(Padding {
                top: (metrics.cell_height - 8.0) / 2.0,
                ..Padding::ZERO
            }),
            container(small(entry.name.clone(), foreground))
                .width(Length::Fill)
                .clip(true),
            small(entry.status.label(), muted),
        ]
        .spacing(8);
        let active = entry.active;
        let item = button(line)
            .on_press(Message::SelectTab(entry.index))
            .width(Length::Fill)
            .padding([3.0, 10.0])
            .style(move |_theme, status| button::Style {
                background: Some(Background::Color(if active {
                    selection
                } else if matches!(status, button::Status::Hovered) {
                    hover
                } else {
                    surface
                })),
                border: Border {
                    radius: 6.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            });
        // The shown session is marked by an accent edge, as chosen entries
        // are elsewhere (ADR 0027).
        let edge = container(Space::new())
            .width(2)
            .height(Length::Fixed(metrics.cell_height + 6.0))
            .style(move |_theme| container::Style {
                background: Some(Background::Color(if active { accent } else { surface })),
                ..container::Style::default()
            });
        container(row![edge, item]).padding([1.0, 6.0]).into()
    });

    let new_terminal = button(small("+ Terminal".to_owned(), accent))
        .on_press(Message::NewTabClicked)
        .padding([4.0, 8.0])
        .style(move |_theme, status| button::Style {
            background: Some(Background::Color(
                if matches!(status, button::Status::Hovered) {
                    hover
                } else {
                    surface
                },
            )),
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..button::Style::default()
        });

    let list = column![heading("TERMINALS")]
        .extend(sessions)
        .push(Space::new().height(Length::Fill))
        .push(container(new_terminal).padding([8.0, 6.0]));
    let rule = container(Space::new())
        .width(1)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(border)),
            ..container::Style::default()
        });
    row![
        container(list)
            .width(Length::Fixed(WIDTH))
            .height(Length::Fill)
            .style(move |_theme| container::Style {
                background: Some(Background::Color(surface)),
                ..container::Style::default()
            }),
        rule
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_named_after_their_directory_then_their_title() {
        assert_eq!(session_name(Some("/home/me/woop"), Some("bash")), "woop");
        assert_eq!(session_name(Some(r"C:\Users\me\woop\"), None), "woop");
        assert_eq!(
            session_name(None, Some(r"C:\WINDOWS\System32\powershell.exe")),
            "powershell.exe"
        );
        assert_eq!(session_name(Some("/"), Some("vim")), "vim");
        assert_eq!(session_name(None, Some("   ")), "Terminal");
        assert_eq!(session_name(None, None), "Terminal");
    }

    #[test]
    fn statuses_read_as_short_labels() {
        assert_eq!(Status::Idle.label(), "");
        assert_eq!(Status::Running.label(), "running");
        assert_eq!(Status::Failed(127).label(), "exit 127");
    }
}
