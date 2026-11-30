//! The sessions sidebar (ADR 0030): every tab as a session, with its name
//! and status, in place of a strip of tabs. Agent sessions are drawn as
//! cards above the terminals once they exist (milestone 8).

use iced::keyboard::{Key, key::Named};
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, text};
use iced::{Background, Border, Element, Length, Padding};

use crate::Message;
use crate::activity::State;
use crate::theme::{self, Palette};
use crate::view::Metrics;

/// Width of the sidebar when Woop starts, in logical pixels.
pub const WIDTH: f32 = 250.0;

/// The narrowest and widest it can be made.
const WIDTHS: (f32, f32) = (160.0, 600.0);

/// Longest name a user can give a session, in characters.
const MAX_NAME_CHARS: usize = 32;

/// The sidebar's width while its edge is dragged to `x`.
pub fn width_at(x: f32) -> f32 {
    x.clamp(WIDTHS.0, WIDTHS.1)
}

/// What a key does while a session is renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// The name is still being typed.
    Go,
    /// Keep the name.
    Done,
    /// Leave the old name.
    Cancel,
}

/// Applies a key press to the name being typed.
pub fn edit_name(name: &mut String, key: &Key, text: Option<&str>) -> Edit {
    match key {
        Key::Named(Named::Enter) => return Edit::Done,
        Key::Named(Named::Escape) => return Edit::Cancel,
        Key::Named(Named::Backspace) => {
            name.pop();
            return Edit::Go;
        }
        _ => {}
    }
    let typed = text.unwrap_or_default().chars();
    let allowed = typed.filter(|&ch| !ch.is_control() && !crate::completion::is_deceptive(ch));
    for ch in allowed {
        if name.chars().count() < MAX_NAME_CHARS {
            name.push(ch);
        }
    }
    Edit::Go
}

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
    /// What its card shows, if it runs an agent (ADR 0031).
    pub agent: Option<AgentCard>,
}

/// What an agent session's card shows besides its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCard {
    /// Whole minutes since it started.
    pub minutes: u64,
    /// The directory it started in.
    pub directory: Option<String>,
    /// Whether it works or waits for the user.
    pub state: State,
    /// It began to wait while the user was not looking.
    pub attention: bool,
    /// The last notice it sent, if the user has not typed since. Cleaned,
    /// but written by the program.
    pub notice: Option<String>,
}

impl AgentCard {
    /// The card's second line: where it runs and for how long.
    pub fn detail(&self) -> String {
        let time = match self.minutes {
            0 => "just started".to_owned(),
            minutes if minutes < 60 => format!("{minutes} min"),
            minutes => format!("{} h {} min", minutes / 60, minutes % 60),
        };
        match &self.directory {
            Some(directory) => format!("{directory} · {time}"),
            None => time,
        }
    }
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

/// Builds the sidebar for `entries`: agent sessions as cards, then the
/// terminals, then the buttons that open sessions. With `menu_open`, the
/// installed `agents` (from agent search `search`) are listed to start one.
pub fn view<'a>(
    entries: &[Entry],
    agents: &[woop_config::Agent],
    search: u64,
    menu_open: bool,
    width: f32,
    palette: &Palette,
    metrics: Metrics,
) -> Element<'a, Message> {
    let (foreground, background) = (palette.foreground, palette.background);
    let surface = theme::raised(background, foreground);
    let hover = theme::raised(surface, foreground);
    let muted = theme::dim(foreground, background);
    let (success, warning) = (palette.success, palette.warning);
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

    // Agents first, as cards with how long they have run (ADR 0031).
    let cards = entries.iter().filter_map(|entry| {
        let card = entry.agent.as_ref()?;
        let active = entry.active;
        let wash = theme::tint(accent, surface);
        let (label, color) = match (card.attention, card.state) {
            (true, _) => ("needs you", warning),
            (false, State::Working) => ("working", success),
            (false, State::Waiting) => ("waiting", muted),
        };
        let badge_wash = theme::tint(color, surface);
        let badge = container(small(label.to_owned(), color))
            .padding([0.0, 6.0])
            .style(move |_theme| container::Style {
                background: Some(Background::Color(badge_wash)),
                border: Border {
                    radius: 4.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });
        // Quoted: they are the program's words, not Woop's.
        let notice = card
            .notice
            .as_ref()
            .map(|notice| format!("“{notice}”"))
            .map(|notice| container(small(notice, warning)).clip(true));
        let content = column![
            row![
                container(small(entry.name.clone(), foreground))
                    .width(Length::Fill)
                    .clip(true),
                badge,
            ]
            .spacing(8),
            container(small(card.detail(), muted)).clip(true),
        ]
        .push(notice)
        .spacing(2);
        let item = button(content)
            .on_press(Message::SelectTab(entry.index))
            .width(Length::Fill)
            .padding(8)
            .style(move |_theme, status| button::Style {
                background: Some(Background::Color(if active {
                    wash
                } else if matches!(status, button::Status::Hovered) {
                    hover
                } else {
                    surface
                })),
                border: Border {
                    color: if active { accent } else { border },
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..button::Style::default()
            });
        // A click with the right button renames it.
        let item = mouse_area(item).on_right_press(Message::RenameTab(entry.index));
        Some(container(item).padding([3.0, 8.0]).into())
    });
    let cards: Vec<Element<'a, Message>> = cards.collect();

    let sessions = entries
        .iter()
        .filter(|entry| entry.agent.is_none())
        .map(|entry| {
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
            let item = mouse_area(row![edge, item]).on_right_press(Message::RenameTab(entry.index));
            container(item).padding([1.0, 6.0]).into()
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

    let new_agent = button(small("+ Agent".to_owned(), accent))
        .on_press(Message::ToggleAgentMenu)
        .padding([4.0, 8.0])
        .style(move |_theme, status| button::Style {
            background: Some(Background::Color(
                if menu_open || matches!(status, button::Status::Hovered) {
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
    // The installed agents, listed above the buttons while the menu is open.
    let mut menu = column![];
    if menu_open {
        menu = menu.push(heading("START AN AGENT"));
        if agents.is_empty() {
            menu = menu.push(
                container(small("None found in PATH".to_owned(), muted)).padding([2.0, 12.0]),
            );
        }
        for (index, agent) in agents.iter().enumerate() {
            menu = menu.push(
                container(
                    button(small(agent.name.clone(), foreground))
                        .on_press(Message::NewAgent(search, index))
                        .width(Length::Fill)
                        .padding([3.0, 10.0])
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
                        }),
                )
                .padding([1.0, 6.0]),
            );
        }
    }

    let mut list = column![];
    if !cards.is_empty() {
        list = list.push(heading("AGENTS")).extend(cards);
    }
    let sessions = list.push(heading("TERMINALS")).extend(sessions);
    // Only the sessions scroll; the buttons stay in view.
    let list = column![]
        .push(scrollable(sessions).height(Length::Fill))
        .push(menu)
        .push(container(row![new_agent, new_terminal].spacing(4)).padding([8.0, 6.0]));
    let rule = container(Space::new())
        .width(1)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            background: Some(Background::Color(border)),
            ..container::Style::default()
        });
    // Wider than the line drawn, so that it can be caught with the mouse.
    let rule = mouse_area(
        container(rule)
            .padding(Padding {
                left: 5.0,
                ..Padding::ZERO
            })
            .style(move |_theme| container::Style {
                background: Some(Background::Color(surface)),
                ..container::Style::default()
            }),
    )
    .interaction(iced::mouse::Interaction::ResizingHorizontally)
    .on_press(Message::SidebarGrab);
    row![
        container(list)
            .width(Length::Fixed(width - 6.0))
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
    fn agent_cards_say_where_and_for_how_long() {
        let card = |minutes, directory: Option<&str>| AgentCard {
            minutes,
            directory: directory.map(str::to_owned),
            state: State::Working,
            attention: false,
            notice: None,
        };
        assert_eq!(card(0, Some("woop")).detail(), "woop · just started");
        assert_eq!(card(18, Some("woop")).detail(), "woop · 18 min");
        assert_eq!(card(125, None).detail(), "2 h 5 min");
    }

    #[test]
    fn names_are_typed_bounded_and_without_hidden_characters() {
        let mut name = String::from("ab");
        let key = Key::Character("x".into());
        assert_eq!(
            edit_name(&mut name, &key, Some("ñ\u{202e}\u{1b}")),
            Edit::Go
        );
        assert_eq!(name, "abñ");
        edit_name(&mut name, &Key::Named(Named::Backspace), Some("\u{8}"));
        assert_eq!(name, "ab");
        edit_name(&mut name, &key, Some(&"x".repeat(100)));
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
        let enter = Key::Named(Named::Enter);
        assert_eq!(edit_name(&mut name, &enter, Some("\r")), Edit::Done);
        let escape = Key::Named(Named::Escape);
        assert_eq!(edit_name(&mut name, &escape, None), Edit::Cancel);
    }

    #[test]
    fn the_width_stays_within_bounds() {
        assert_eq!(width_at(-50.0), WIDTHS.0);
        assert_eq!(width_at(300.0), 300.0);
        assert_eq!(width_at(9_000.0), WIDTHS.1);
    }

    #[test]
    fn statuses_read_as_short_labels() {
        assert_eq!(Status::Idle.label(), "");
        assert_eq!(Status::Running.label(), "running");
        assert_eq!(Status::Failed(127).label(), "exit 127");
    }
}
