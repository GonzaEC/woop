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
    /// The last command failed with this exit code.
    Failed(i32),
}

/// One session in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Index of its tab.
    pub index: usize,
    /// Its name.
    pub name: String,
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
        (None, Status::Idle) => None,
        (None, Status::Running) => Some(("Running".to_owned(), style.muted)),
        (None, Status::Failed(code)) => Some((format!("Exit code {code}"), style.failure)),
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
        let mut lines = column![container(name).width(Length::Fill).clip(true)].spacing(1);
        if let Some((detail, color)) = detail {
            lines = lines.push(container(ui::label(detail, ui::SMALL, color)).clip(true));
        }
        // Quoted: they are the program's words, not Woop's.
        if let Some(notice) = entry.agent.as_ref().and_then(|card| card.notice.as_ref()) {
            let notice = ui::label(format!("“{notice}”"), ui::SMALL, style.muted);
            lines = lines.push(container(notice).clip(true));
        }
        let item =
            button(row![container(icon.view(16.0, color)).padding([1.0, 0.0]), lines].spacing(9))
                .on_press(Message::SelectTab(entry.index))
                .width(Length::Fill)
                .padding([6.0, 9.0])
                .style(ui::row_style(style, entry.active));
        // A click with the right button renames it.
        mouse_area(item)
            .on_right_press(Message::RenameTab(entry.index))
            .into()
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
    let content = column![scrollable(list).height(Length::Fill), bottom].spacing(8);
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
    fn sessions_are_grouped_by_project_in_order_of_appearance() {
        let entry = |index, project: Option<&str>| Entry {
            index,
            name: String::new(),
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
