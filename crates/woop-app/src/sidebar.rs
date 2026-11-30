//! The sessions sidebar (ADR 0030): every tab as a session, with its name
//! and status, in place of a strip of tabs. Agent sessions are drawn as
//! cards above the terminals once they exist (milestone 8).

use iced::keyboard::{Key, key::Named};
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable};
use iced::{Color, Element, Length, Padding};

use crate::Message;
use crate::activity::State;
use crate::ui::{self, Icon, Style};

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
    /// The last command failed.
    Failed,
}

/// One session in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Index of its tab.
    pub index: usize,
    /// Its name.
    pub name: String,
    /// The last command submitted in it, as it may be drawn.
    pub command: Option<String>,
    /// The project it belongs to: the directory it is in.
    pub project: Option<String>,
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
    /// Whether it works or waits for the user.
    pub state: State,
    /// It began to wait while the user was not looking.
    pub attention: bool,
    /// The last notice it sent, if the user has not typed since. Cleaned,
    /// but written by the program.
    pub notice: Option<String>,
}

impl AgentCard {
    /// For how long it has run.
    pub fn time(&self) -> String {
        match self.minutes {
            0 => "just started".to_owned(),
            minutes if minutes < 60 => format!("{minutes} min"),
            minutes => format!("{} h {} min", minutes / 60, minutes % 60),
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

/// What can be done with a session from its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    /// Give it a name.
    Rename,
    /// Open a terminal in the same directory.
    NewHere,
    /// Split its focused pane to the right.
    SplitRight,
    /// Split its focused pane down.
    SplitDown,
    /// Move it before the previous session of its project.
    MoveUp,
    /// Move it after the next session of its project.
    MoveDown,
    /// End it.
    Close,
}

/// Width and height of the menu, for it to stay within the window.
const MENU: (f32, f32) = (210.0, 272.0);

/// Where the menu of a session goes, for dots at `place` in a window of
/// `size`, with the list scrolled by `scrolled`.
pub fn menu_place(place: iced::Point, scrolled: f32, size: iced::Size) -> iced::Point {
    let within = |value: f32, space: f32| value.min(space - 8.0).max(8.0);
    iced::Point::new(
        within(place.x, size.width - MENU.0),
        within(place.y - scrolled, size.height - MENU.1),
    )
}

/// The menu of a session. With `confirm`, something still runs in it, and
/// closing it has to be chosen again.
pub fn menu<'a>(style: Style, confirm: bool) -> Element<'a, Message> {
    let item = |name: &str, action: SessionAction, color: Color| {
        button(ui::label(name.to_owned(), ui::TEXT, color))
            .on_press(Message::SessionAction(action))
            .width(Length::Fill)
            .padding([6.0, 10.0])
            .style(ui::row_style(style, false))
    };
    let line = || container(Space::new().width(Length::Fill).height(1)).style(ui::fill(style.line));
    let close = if confirm {
        "Still running: close anyway"
    } else {
        "Close session"
    };
    use SessionAction as A;
    let items = column![
        item("Rename", A::Rename, style.text),
        item("New terminal here", A::NewHere, style.text),
        line(),
        item("Split right", A::SplitRight, style.text),
        item("Split down", A::SplitDown, style.text),
        line(),
        item("Move up", A::MoveUp, style.text),
        item("Move down", A::MoveDown, style.text),
        line(),
        item(close, A::Close, style.failure),
    ]
    .spacing(2);
    container(items)
        .width(Length::Fixed(MENU.0))
        .padding(5)
        .style(ui::surface(style.card, style.line, 8.0))
        .into()
}

/// The tab that takes the place of tab `index` when its session moves by
/// one within its project.
pub fn neighbour(entries: &[Entry], index: usize, down: bool) -> Option<usize> {
    let project = &entries.iter().find(|entry| entry.index == index)?.project;
    let mut same = entries.iter().filter(|entry| entry.project == *project);
    if down {
        same.find(|entry| entry.index > index).map(|e| e.index)
    } else {
        same.rfind(|entry| entry.index < index).map(|e| e.index)
    }
}

/// The sessions by project, each project where its first session is.
fn by_project(entries: &[Entry]) -> Vec<(Option<&str>, Vec<&Entry>)> {
    let mut groups: Vec<(Option<&str>, Vec<&Entry>)> = Vec::new();
    for entry in entries {
        let project = entry.project.as_deref();
        match groups.iter_mut().find(|(name, _)| *name == project) {
            Some((_, sessions)) => sessions.push(entry),
            None => groups.push((project, vec![entry])),
        }
    }
    groups
}

/// What a session's second line says, and in which colour.
fn detail(entry: &Entry, style: Style) -> Option<(String, Color)> {
    match (&entry.agent, entry.status) {
        (Some(card), _) if card.attention => Some(("Needs you".to_owned(), style.warning)),
        (Some(card), _) => {
            let state = match card.state {
                State::Working => "Working",
                State::Waiting => "Waiting",
            };
            Some((format!("{state} · {}", card.time()), style.muted))
        }
        (None, status) => {
            // Quoted, as notices are: they are not Woop's words.
            let command = entry.command.as_ref().map(|command| format!("“{command}”"));
            match status {
                // Not of the session the user is looking at.
                Status::Failed if !entry.active => {
                    Some((command.unwrap_or("Failed".to_owned()), style.failure))
                }
                Status::Running => Some((command.unwrap_or("Running".to_owned()), style.accent)),
                _ => command.map(|command| (command, style.muted)),
            }
        }
    }
}

/// Builds the sidebar for `entries`: the sessions of each project, then the
/// buttons that open sessions. With `menu_open`, the installed `agents`
/// (from agent search `search`) are listed to start one.
pub fn view<'a>(
    entries: &[Entry],
    agents: &[woop_config::Agent],
    search: u64,
    menu_open: bool,
    width: f32,
    style: Style,
) -> Element<'a, Message> {
    let session = |entry: &Entry| -> Element<'a, Message> {
        let detail = detail(entry, style);
        let attention = entry.agent.as_ref().is_some_and(|card| card.attention);
        let icon = match entry.agent {
            Some(_) => Icon::Agent,
            None => Icon::Terminal,
        };
        let color = match &detail {
            Some((_, color)) if attention => *color,
            _ if entry.active => style.text,
            _ => style.muted,
        };
        let name = if entry.active {
            ui::title(entry.name.clone(), style.text)
        } else {
            ui::label(entry.name.clone(), ui::TEXT, style.text)
        };
        // Room for the dots, which lie over the end of the row.
        let room = width - 84.0;
        let mut lines = column![container(name).width(Length::Fill).clip(true)].spacing(1);
        if let Some((detail, color)) = detail {
            lines = lines
                .push(container(ui::label(ui::cut(&detail, room), ui::SMALL, color)).clip(true));
        }
        // Quoted: they are the program's words, not Woop's.
        if let Some(notice) = entry.agent.as_ref().and_then(|card| card.notice.as_ref()) {
            let notice = ui::label(
                ui::cut(&format!("“{notice}”"), room),
                ui::SMALL,
                style.muted,
            );
            lines = lines.push(container(notice).clip(true));
        }
        let item =
            button(row![container(icon.view(16.0, color)).padding([1.0, 0.0]), lines].spacing(9))
                .on_press(Message::SelectTab(entry.index))
                .width(Length::Fill)
                .padding([6.0, 9.0])
                .style(ui::row_style(style, entry.active));
        // The dots lie over the row's end and open its menu.
        let dots = container(ui::dots(
            !entry.active,
            style,
            entry.index,
            Message::SessionMenu,
        ))
        .align_right(Length::Fill)
        .padding(Padding {
            top: 4.0,
            right: 4.0,
            ..Padding::ZERO
        });
        iced::widget::stack![item, dots].into()
    };
    let mut list = column![].spacing(1);
    for (project, sessions) in by_project(entries) {
        let name = project.unwrap_or("Sessions").to_owned();
        list = list.push(
            container(ui::label(name, ui::SMALL, style.muted)).padding(Padding {
                top: 10.0,
                bottom: 4.0,
                left: 9.0,
                right: 9.0,
            }),
        );
        for entry in sessions {
            list = list.push(session(entry));
        }
    }

    let action = |icon: Icon, name: &str, message: Message, chosen: bool| {
        button(
            row![
                icon.view(16.0, style.muted),
                ui::label(name.to_owned(), ui::TEXT, style.text)
            ]
            .spacing(9)
            .align_y(iced::alignment::Vertical::Center),
        )
        .on_press(message)
        .width(Length::Fill)
        .padding([6.0, 9.0])
        .style(ui::row_style(style, chosen))
    };
    let mut bottom = column![].spacing(1);
    if menu_open {
        // The installed agents, on a card above the button.
        let mut menu = column![].spacing(1);
        if agents.is_empty() {
            let none = ui::label("No agents found in PATH", ui::SMALL, style.muted);
            menu = menu.push(container(none).padding([6.0, 9.0]));
        }
        for (index, agent) in agents.iter().enumerate() {
            let start = Message::NewAgent(search, index);
            menu = menu.push(action(Icon::Agent, &agent.name, start, false));
        }
        bottom = bottom.push(
            container(menu)
                .padding(4)
                .width(Length::Fill)
                .style(ui::surface(style.card, style.line, 8.0)),
        );
    }
    let bottom = bottom
        .push(action(
            Icon::Agent,
            "New agent",
            Message::ToggleAgentMenu,
            menu_open,
        ))
        .push(action(
            Icon::Plus,
            "New terminal",
            Message::NewTabClicked,
            false,
        ));
    // Only the sessions scroll; the buttons stay in view.
    let content = column![
        scrollable(list)
            .height(Length::Fill)
            .direction(ui::scroll_down())
            .style(ui::scroll_style(style))
            .on_scroll(|view| Message::SidebarScrolled(view.absolute_offset().y)),
        bottom
    ]
    .spacing(8);
    // The space between the sidebar and the panel is the edge to drag.
    let edge = mouse_area(Space::new().width(8).height(Length::Fill))
        .interaction(iced::mouse::Interaction::ResizingHorizontally)
        .on_press(Message::SidebarGrab);
    row![
        container(content)
            .width(Length::Fixed(width - 8.0))
            .height(Length::Fill)
            .padding(Padding {
                top: 0.0,
                bottom: 10.0,
                left: 8.0,
                right: 0.0,
            }),
        edge
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_move_within_their_project() {
        let entry = |index, project: &str| Entry {
            index,
            name: String::new(),
            command: None,
            project: Some(project.to_owned()),
            status: Status::Idle,
            active: false,
            agent: None,
        };
        let entries = [entry(0, "a"), entry(1, "b"), entry(2, "a")];
        assert_eq!(neighbour(&entries, 0, true), Some(2));
        assert_eq!(neighbour(&entries, 2, false), Some(0));
        assert_eq!(neighbour(&entries, 0, false), None);
        assert_eq!(neighbour(&entries, 1, true), None);
        assert_eq!(neighbour(&entries, 9, true), None);
    }

    #[test]
    fn the_menu_stays_within_the_window() {
        let size = iced::Size::new(800.0, 600.0);
        let at = |x, y, scrolled| menu_place(iced::Point::new(x, y), scrolled, size);
        assert_eq!(at(200.0, 100.0, 40.0), iced::Point::new(200.0, 60.0));
        let corner = at(790.0, 590.0, 0.0);
        assert!(corner.x + MENU.0 <= 800.0 && corner.y + MENU.1 <= 600.0);
        assert_eq!(at(200.0, 100.0, 900.0).y, 8.0);
    }

    #[test]
    fn sessions_are_grouped_by_project_in_order_of_appearance() {
        let entry = |index, project: Option<&str>| Entry {
            index,
            name: String::new(),
            command: None,
            project: project.map(str::to_owned),
            status: Status::Idle,
            active: false,
            agent: None,
        };
        let entries = [
            entry(0, Some("woop")),
            entry(1, None),
            entry(2, Some("api")),
            entry(3, Some("woop")),
        ];
        let groups: Vec<_> = by_project(&entries)
            .into_iter()
            .map(|(name, list)| (name, list.iter().map(|e| e.index).collect::<Vec<_>>()))
            .collect();
        assert_eq!(
            groups,
            [
                (Some("woop"), vec![0, 3]),
                (None, vec![1]),
                (Some("api"), vec![2])
            ]
        );
    }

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
}
