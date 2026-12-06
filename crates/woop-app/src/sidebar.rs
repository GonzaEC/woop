//! The sessions sidebar (ADR 0030, 0035): every session, with its name and
//! what it is doing, grouped by project.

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
    /// Its tab.
    pub id: u64,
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

/// The name of a session whose directory is not known: the title its program
/// set (the last part of a path), or else `Terminal`.
pub fn session_name(title: Option<&str>) -> String {
    let last = |title: &'_ str| {
        let title = title.trim_end_matches(['/', '\\']);
        title
            .rsplit(['/', '\\'])
            .next()
            .map(str::trim)
            .map(str::to_owned)
    };
    title
        .and_then(last)
        .filter(|name| !name.is_empty())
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
    /// End it, and keep what it was, to open it again (ADR 0061).
    Archive,
    /// End it.
    Close,
}

/// Width and height of the menu, for it to stay within the window.
const MENU: (f32, f32) = (210.0, 304.0);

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
/// what was chosen, closing or archiving, has to be chosen again.
pub fn menu<'a>(style: Style, confirm: Option<SessionAction>) -> Element<'a, Message> {
    let item = |name: &str, action: SessionAction, color: Color| {
        button(ui::label(name.to_owned(), ui::TEXT, color))
            .on_press(Message::SessionAction(action))
            .width(Length::Fill)
            .padding([6.0, 10.0])
            .style(ui::row_style(style, false))
    };
    let line = || container(Space::new().width(Length::Fill).height(1)).style(ui::fill(style.line));
    let close = if confirm == Some(SessionAction::Close) {
        "Still running: close anyway"
    } else {
        "Close session"
    };
    let archive = if confirm == Some(SessionAction::Archive) {
        "Still running: archive anyway"
    } else {
        "Archive"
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
        item(archive, A::Archive, style.text),
        item(close, A::Close, style.failure),
    ]
    .spacing(2);
    container(items)
        .width(Length::Fixed(MENU.0))
        .padding(5)
        .style(ui::surface(style.card, style.line, ui::PANEL_RADIUS))
        .into()
}

/// The tab that takes the place of tab `index` when its session moves by
/// one within its list, as the sidebar shows it with `filter` and `query`:
/// agents and terminals are listed apart, and agents that need the user
/// stay first. None when no session listed next to it can trade places.
pub fn neighbour(
    entries: &[Entry],
    filter: Filter,
    query: &str,
    index: usize,
    down: bool,
) -> Option<usize> {
    let (agents, terminals) = listed(entries, filter, query);
    let asks = |entry: &Entry| entry.agent.as_ref().is_some_and(|card| card.attention);
    for list in [agents, terminals] {
        let Some(at) = list.iter().position(|entry| entry.index == index) else {
            continue;
        };
        let other = if down {
            list.get(at + 1)
        } else {
            at.checked_sub(1).and_then(|before| list.get(before))
        };
        // Those that need the user are listed first whatever their place:
        // trading places with one of them would show no change.
        return other
            .filter(|other| asks(other) == asks(list[at]))
            .map(|other| other.index);
    }
    None
}

/// Which sessions the sidebar lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    /// Every session.
    #[default]
    All,
    /// Agents that wait for the user.
    Waiting,
    /// Agents that work, and terminals that run a command.
    Working,
}

impl Filter {
    /// Every filter, in the order they are shown.
    const ALL: [Self; 3] = [Self::All, Self::Waiting, Self::Working];

    /// Whether `entry` is listed.
    pub fn admits(self, entry: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::Waiting => entry
                .agent
                .as_ref()
                .is_some_and(|card| card.attention || card.state == State::Waiting),
            Self::Working => match &entry.agent {
                Some(card) => card.state == State::Working && !card.attention,
                None => entry.status == Status::Running,
            },
        }
    }

    /// Its name.
    fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Waiting => "Waiting",
            Self::Working => "Working",
        }
    }
}

/// Whether `entry` matches what was typed in the search: every word of
/// `query` is in its name, project, last command or agent's notice, with
/// any case.
pub fn matches(entry: &Entry, query: &str) -> bool {
    // Nothing searched: every session, without building any text.
    if query.trim().is_empty() {
        return true;
    }
    let words: String = [
        Some(entry.name.as_str()),
        entry.project.as_deref(),
        entry.command.as_deref(),
        entry.agent.as_ref().and_then(|card| card.notice.as_deref()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| words.contains(word))
}

/// The sessions listed, agents first, those that need the user before the
/// others; then terminals. Each list keeps the order of the tabs.
pub fn listed<'e>(
    entries: &'e [Entry],
    filter: Filter,
    query: &str,
) -> (Vec<&'e Entry>, Vec<&'e Entry>) {
    let shown = entries
        .iter()
        .filter(|entry| filter.admits(entry) && matches(entry, query));
    let (mut agents, terminals): (Vec<&Entry>, Vec<&Entry>) =
        shown.partition(|entry| entry.agent.is_some());
    // Stable: the order of the tabs stays within each kind.
    agents.sort_by_key(|entry| !entry.agent.as_ref().is_some_and(|card| card.attention));
    (agents, terminals)
}

/// What an agent's badge says, and in which colour.
fn badge(card: &AgentCard, style: Style) -> (&'static str, Color) {
    match card.state {
        _ if card.attention => ("Needs you", style.warning),
        State::Working => ("Working", style.accent),
        State::Waiting => ("Waiting", style.muted),
    }
}

/// The colour of a terminal's dot: what it is doing.
fn dot_color(entry: &Entry, style: Style) -> Color {
    match entry.status {
        Status::Running => style.accent,
        // Not of the session the user is looking at.
        Status::Failed if !entry.active => style.failure,
        _ => style.muted,
    }
}

/// A label on a tinted background of its own colour.
fn tag<'a>(text: &'a str, color: Color) -> Element<'a, Message> {
    container(ui::label(text, ui::SMALL, color))
        .padding([1.0, 6.0])
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(Color { a: 0.14, ..color })),
            border: iced::Border {
                radius: ui::RADIUS.into(),
                ..iced::Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// What the sidebar shows besides its sessions.
pub struct View<'v> {
    /// The installed agents, to start one.
    pub agents: &'v [woop_config::Agent],
    /// The agent search they come from.
    pub search: u64,
    /// The list of agents to start is open.
    pub menu_open: bool,
    /// Its width.
    pub width: f32,
    /// Which sessions it lists.
    pub filter: Filter,
    /// What is typed in its search, while it is being typed.
    pub query: Option<&'v str>,
    /// The archived sessions, the latest first (ADR 0061).
    pub archived: &'v [woop_config::state::Archived],
    /// Their list is open.
    pub archived_open: bool,
}

/// How long ago `when` was, from `now`, both in seconds since 1970: by
/// days, which is all an archived session needs.
pub fn ago(when: u64, now: u64) -> String {
    const DAY: u64 = 24 * 60 * 60;
    match now.saturating_sub(when) / DAY {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        days => format!("{days} days ago"),
    }
}

/// Builds the sidebar for `entries` (ADR 0060): the buttons that open
/// sessions and the search, the filters, then the agents on cards and the
/// terminals in a list.
pub fn view<'a>(entries: &[Entry], view: View<'_>, style: Style) -> Element<'a, Message> {
    let View {
        agents,
        search,
        menu_open,
        width,
        filter,
        query,
        archived,
        archived_open,
    } = view;
    // Room for the time or the dots at the end of a row.
    let room = width - 96.0;
    let with_dots = |item: Element<'a, Message>, entry: &Entry, top: f32| -> Element<'a, Message> {
        // The dots lie over the row's end and open its menu.
        let dots = container(ui::dots(
            !entry.active,
            style,
            entry.id,
            Message::SessionMenu,
        ))
        .align_right(Length::Fill)
        .padding(Padding {
            top,
            right: 4.0,
            ..Padding::ZERO
        });
        iced::widget::stack![item, dots].into()
    };
    let card = |entry: &Entry| -> Element<'a, Message> {
        let Some(agent) = &entry.agent else {
            return Space::new().into();
        };
        let (state, color) = badge(agent, style);
        let name = if entry.active {
            ui::title(entry.name.clone(), style.text)
        } else {
            ui::label(entry.name.clone(), ui::TEXT, style.text)
        };
        let first = row![
            Icon::Agent.view(16.0, color),
            container(name).clip(true),
            tag(state, color),
            Space::new().width(Length::Fill),
            ui::label(agent.time(), ui::SMALL, style.muted),
            // Where the dots lie.
            Space::new().width(22),
        ]
        .spacing(8)
        .align_y(iced::alignment::Vertical::Center);
        // Quoted: the notice is the program's words, not Woop's.
        let second = match (&entry.project, &agent.notice) {
            (Some(project), Some(notice)) => format!("{project} · “{notice}”"),
            (None, Some(notice)) => format!("“{notice}”"),
            (Some(project), None) => project.clone(),
            (None, None) => String::new(),
        };
        let mut lines = column![first].spacing(4);
        if !second.is_empty() {
            let second = ui::label(ui::cut(&second, room + 40.0), ui::SMALL, style.muted);
            lines = lines.push(container(second).clip(true));
        }
        let edge = if agent.attention {
            Color {
                a: 0.5,
                ..style.warning
            }
        } else if entry.active {
            Color {
                a: 0.5,
                ..style.accent
            }
        } else {
            style.line
        };
        let item = button(lines)
            .on_press(Message::SelectTab(entry.id))
            .width(Length::Fill)
            .padding([9.0, 10.0])
            .style(move |_theme, status| button::Style {
                background: Some(iced::Background::Color(
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        style.hover
                    } else {
                        style.card
                    },
                )),
                text_color: style.text,
                border: iced::Border {
                    color: edge,
                    width: 1.0,
                    radius: ui::PANEL_RADIUS.into(),
                },
                ..button::Style::default()
            });
        with_dots(item.into(), entry, 7.0)
    };
    let terminal = |entry: &Entry| -> Element<'a, Message> {
        let name = if entry.active {
            ui::title(entry.name.clone(), style.text)
        } else {
            ui::label(entry.name.clone(), ui::TEXT, style.text)
        };
        let color = if entry.active {
            style.text
        } else {
            style.muted
        };
        let line = row![
            ui::dot(dot_color(entry, style)),
            Icon::Terminal.view(16.0, color),
            container(name).width(Length::Fill).clip(true),
            Space::new().width(22),
        ]
        .spacing(9)
        .align_y(iced::alignment::Vertical::Center);
        let item = button(line)
            .on_press(Message::SelectTab(entry.id))
            .width(Length::Fill)
            .padding([6.0, 9.0])
            .style(ui::row_style(style, entry.active));
        with_dots(item.into(), entry, 3.0)
    };
    let heading = |name: &str| {
        container(ui::label(name.to_owned(), ui::SMALL, style.muted)).padding(Padding {
            top: 10.0,
            bottom: 4.0,
            left: 9.0,
            right: 9.0,
        })
    };

    let (listed_agents, listed_terminals) = listed(entries, filter, query.unwrap_or(""));
    let mut list = column![].spacing(2);
    if !listed_agents.is_empty() {
        list = list.push(heading("Agents"));
        for entry in listed_agents {
            list = list.push(card(entry));
        }
    }
    if !listed_terminals.is_empty() {
        list = list.push(heading("Terminals"));
        for entry in listed_terminals {
            list = list.push(terminal(entry));
        }
    }
    if entries
        .iter()
        .all(|entry| !filter.admits(entry) || !matches(entry, query.unwrap_or("")))
    {
        let none = if entries.is_empty() {
            "No sessions"
        } else {
            "No session matches"
        };
        list = list.push(container(ui::label(none, ui::SMALL, style.muted)).padding([12.0, 9.0]));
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
    let mut top = column![
        action(Icon::Plus, "New terminal", Message::NewTabClicked, false),
        action(
            Icon::Agent,
            "New agent",
            Message::ToggleAgentMenu,
            menu_open,
        ),
    ]
    .spacing(1);
    if menu_open {
        // The installed agents, on a card under the button.
        let mut menu = column![].spacing(1);
        if agents.is_empty() {
            let none = ui::label("No agents found in PATH", ui::SMALL, style.muted);
            menu = menu.push(container(none).padding([6.0, 9.0]));
        }
        for (index, agent) in agents.iter().enumerate() {
            let start = Message::NewAgent(search, index);
            let name = crate::glyphs::drawable_name(&agent.name, ui::font());
            menu = menu.push(action(Icon::Agent, &name, start, false));
        }
        top = top.push(
            container(menu)
                .padding(4)
                .width(Length::Fill)
                .style(ui::surface(style.card, style.line, ui::RADIUS)),
        );
    }
    // The search: what is typed, with a caret, while it is typed.
    let searching = query.is_some();
    let (typed, color) = match query {
        Some(query) => (format!("{query}\u{2502}"), style.text),
        None => ("Search sessions".to_owned(), style.muted),
    };
    let field = button(
        row![
            Icon::Search.view(14.0, style.muted),
            container(ui::label(ui::cut(&typed, room), ui::TEXT, color))
                .width(Length::Fill)
                .clip(true),
        ]
        .spacing(9)
        .align_y(iced::alignment::Vertical::Center),
    )
    .on_press(Message::SessionSearchOpen)
    .width(Length::Fill)
    .padding([6.0, 9.0])
    .style(move |_theme, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then_some(iced::Background::Color(style.hover)),
        text_color: style.text,
        border: iced::Border {
            color: if searching {
                Color {
                    a: 0.6,
                    ..style.accent
                }
            } else {
                style.line
            },
            width: 1.0,
            radius: ui::RADIUS.into(),
        },
        ..button::Style::default()
    });
    let mut chips = row![].spacing(4);
    for choice in Filter::ALL {
        let count = entries.iter().filter(|entry| choice.admits(entry)).count();
        let mut chip = row![].spacing(5).align_y(iced::alignment::Vertical::Center);
        match choice {
            Filter::All => {}
            Filter::Waiting => chip = chip.push(ui::dot(style.warning)),
            Filter::Working => chip = chip.push(ui::dot(style.accent)),
        }
        let chosen = choice == filter;
        chip = chip
            .push(ui::label(
                choice.name(),
                ui::SMALL,
                if chosen { style.text } else { style.muted },
            ))
            .push(ui::label(count.to_string(), ui::SMALL, style.muted));
        chips = chips.push(
            button(chip)
                .on_press(Message::SidebarFilter(choice))
                .padding([3.0, 8.0])
                .style(move |_theme, status| button::Style {
                    background: if chosen {
                        Some(iced::Background::Color(style.chosen))
                    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        Some(iced::Background::Color(style.hover))
                    } else {
                        None
                    },
                    text_color: style.text,
                    border: iced::Border {
                        color: style.line,
                        width: 1.0,
                        radius: ui::RADIUS.into(),
                    },
                    ..button::Style::default()
                }),
        );
    }
    // Only the sessions scroll; the buttons, the search and the filters stay
    // in view.
    let mut content = column![
        top,
        field,
        chips,
        scrollable(list)
            .height(Length::Fill)
            .direction(ui::scroll_down())
            .style(ui::scroll_style(style))
            .on_scroll(|view| Message::SidebarScrolled(view.absolute_offset().y)),
    ]
    .spacing(8);
    if !archived.is_empty() {
        content = content.push(archived_list(archived, archived_open, room, style));
    }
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

/// The archived sessions at the bottom of the sidebar: a button that shows
/// how many there are, and, open, a row for each that opens it again, with
/// a button that forgets it.
fn archived_list<'a>(
    archived: &[woop_config::state::Archived],
    open: bool,
    room: f32,
    style: Style,
) -> Element<'a, Message> {
    let font = ui::font();
    let toggle = button(
        row![
            Icon::Fold.view(14.0, style.muted),
            container(ui::label(
                format!("Archived ({})", archived.len()),
                ui::SMALL,
                style.muted
            ))
            .width(Length::Fill),
        ]
        .spacing(9)
        .align_y(iced::alignment::Vertical::Center),
    )
    .on_press(Message::ToggleArchived)
    .width(Length::Fill)
    .padding([6.0, 9.0])
    .style(ui::row_style(style, open));
    let mut section = column![toggle].spacing(2);
    if open {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let mut rows = column![].spacing(1);
        for session in archived {
            // The state file can be edited by hand: drawn as text only.
            let name = crate::glyphs::drawable_name(&session.name, font);
            let folder = session
                .directory
                .as_deref()
                .and_then(std::path::Path::file_name)
                .map(|folder| crate::glyphs::drawable_name(&folder.to_string_lossy(), font));
            let what = match (&session.agent, folder) {
                (Some(agent), Some(folder)) => {
                    format!("{} · {folder}", crate::glyphs::drawable_name(agent, font))
                }
                (Some(agent), None) => crate::glyphs::drawable_name(agent, font),
                (None, Some(folder)) => folder,
                (None, None) => "Terminal".to_owned(),
            };
            let icon = if session.agent.is_some() {
                Icon::Agent
            } else {
                Icon::Terminal
            };
            let lines = column![
                ui::label(ui::cut(&name, room), ui::TEXT, style.text),
                ui::label(
                    ui::cut(&format!("{what} · {}", ago(session.when, now)), room),
                    ui::SMALL,
                    style.muted
                ),
            ]
            .spacing(1);
            let restore = button(
                row![
                    icon.view(16.0, style.muted),
                    container(lines).width(Length::Fill).clip(true)
                ]
                .spacing(9)
                .align_y(iced::alignment::Vertical::Center),
            )
            .on_press(Message::RestoreArchived(session.clone()))
            .width(Length::Fill)
            .padding([5.0, 9.0])
            .style(ui::row_style(style, false));
            rows = rows.push(
                row![
                    restore,
                    ui::icon_button(
                        Icon::Close,
                        "Forget",
                        style,
                        Message::ForgetArchived(session.clone())
                    ),
                ]
                .spacing(2)
                .align_y(iced::alignment::Vertical::Center),
            );
        }
        section = section.push(
            container(
                scrollable(rows)
                    .direction(ui::scroll_down())
                    .style(ui::scroll_style(style)),
            )
            .max_height(220),
        );
    }
    container(section)
        .padding(Padding {
            top: 6.0,
            ..Padding::ZERO
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal, or with `agent` an agent in that state, needing the user
    /// with `attention`.
    fn entry(index: usize, agent: Option<(State, bool)>, status: Status) -> Entry {
        Entry {
            id: index as u64,
            index,
            name: format!("session {index}"),
            command: None,
            project: Some("woop".to_owned()),
            status,
            active: false,
            agent: agent.map(|(state, attention)| AgentCard {
                minutes: 0,
                state,
                attention,
                notice: None,
            }),
        }
    }

    #[test]
    fn sessions_move_within_their_list() {
        let agent = Some((State::Working, false));
        let entries = [
            entry(0, agent, Status::Idle),
            entry(1, None, Status::Idle),
            entry(2, agent, Status::Idle),
        ];
        let next = |index, down| neighbour(&entries, Filter::All, "", index, down);
        assert_eq!(next(0, true), Some(2));
        assert_eq!(next(2, false), Some(0));
        assert_eq!(next(0, false), None);
        assert_eq!(next(1, true), None);
        assert_eq!(next(9, true), None);
    }

    #[test]
    fn sessions_move_past_what_the_list_shows_not_what_it_hides() {
        let working = Some((State::Working, false));
        let waiting = Some((State::Waiting, false));
        let asks = Some((State::Waiting, true));
        let entries = [
            entry(0, working, Status::Idle),
            entry(1, waiting, Status::Idle),
            entry(2, working, Status::Idle),
            entry(3, asks, Status::Idle),
        ];
        // Filtered, the session hidden between two is passed over.
        assert_eq!(neighbour(&entries, Filter::Working, "", 0, true), Some(2));
        // Searched, only what is found counts.
        let named = |index, down| neighbour(&entries, Filter::All, "session 2", index, down);
        assert_eq!(named(2, false), None);
        // One that needs the user is listed first: trading places with it,
        // or it with another, would show nothing.
        assert_eq!(neighbour(&entries, Filter::All, "", 3, true), None);
        assert_eq!(neighbour(&entries, Filter::All, "", 0, false), None);
        assert_eq!(neighbour(&entries, Filter::All, "", 0, true), Some(1));
    }

    #[test]
    fn agents_come_first_those_that_need_the_user_before_the_others() {
        let entries = [
            entry(0, None, Status::Idle),
            entry(1, Some((State::Working, false)), Status::Idle),
            entry(2, Some((State::Waiting, true)), Status::Idle),
            entry(3, None, Status::Running),
            entry(4, Some((State::Waiting, false)), Status::Idle),
        ];
        let indices = |list: Vec<&Entry>| list.iter().map(|e| e.index).collect::<Vec<_>>();
        let (agents, terminals) = listed(&entries, Filter::All, "");
        assert_eq!(indices(agents), [2, 1, 4]);
        assert_eq!(indices(terminals), [0, 3]);
        let (agents, terminals) = listed(&entries, Filter::Waiting, "");
        assert_eq!((indices(agents), indices(terminals)), (vec![2, 4], vec![]));
        let (agents, terminals) = listed(&entries, Filter::Working, "");
        assert_eq!((indices(agents), indices(terminals)), (vec![1], vec![3]));
    }

    #[test]
    fn archived_sessions_say_how_many_days_ago() {
        const DAY: u64 = 24 * 60 * 60;
        let now = 100 * DAY + 5;
        assert_eq!(ago(now, now), "today");
        assert_eq!(ago(now - DAY + 1, now), "today");
        assert_eq!(ago(now - DAY, now), "yesterday");
        assert_eq!(ago(now - 9 * DAY, now), "9 days ago");
        // A clock set back.
        assert_eq!(ago(now + DAY, now), "today");
    }

    #[test]
    fn the_search_finds_every_word_in_any_case() {
        let mut found = entry(0, Some((State::Waiting, false)), Status::Idle);
        found.name = "Claude".into();
        found.command = Some("cargo test".into());
        if let Some(card) = &mut found.agent {
            card.notice = Some("Ready for review".into());
        }
        assert!(matches(&found, ""));
        assert!(matches(&found, "  "));
        assert!(matches(&found, "claude"));
        assert!(matches(&found, "WOOP cargo"));
        assert!(matches(&found, "review"));
        assert!(!matches(&found, "claude api"));
        let (agents, terminals) = listed(std::slice::from_ref(&found), Filter::All, "nothing");
        assert!(agents.is_empty() && terminals.is_empty());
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
    fn sessions_without_a_directory_are_named_after_their_title() {
        assert_eq!(
            session_name(Some(r"C:\WINDOWS\powershell.exe")),
            "powershell.exe"
        );
        assert_eq!(session_name(Some("vim")), "vim");
        assert_eq!(session_name(Some("   ")), "Terminal");
        assert_eq!(session_name(None), "Terminal");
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
