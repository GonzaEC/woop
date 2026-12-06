//! The settings, shown in place of the panes (ADR 0036). Each change is
//! saved to the configuration file at once and applied from there, so the
//! file and what is shown never differ.

use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Space, button, column, container, row, scrollable, text_input, toggler};
use iced::{Background, Border, Element, Length, Padding, alignment};
use woop_config::edit::{Change, Shortcut};
use woop_config::{Action, Agent, Colors, Config, Shell};

use crate::bindings::{self, Bindings};
use crate::keys::Shortcuts;
use crate::specs::{Source, Specs};
use crate::theme::Palette;
use crate::ui::{self, Icon, Style};
use crate::{Message, glyphs, notify, palette};

/// Longest text typed in a field.
const MAX_FIELD: usize = 1_000;

/// The parts of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Theme, font and movement.
    Appearance,
    /// The shell.
    Terminal,
    /// The agents.
    Agents,
    /// The command specifications.
    Completions,
    /// The shortcuts.
    Shortcuts,
}

/// A text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The font family.
    Font,
    /// The shell and its arguments.
    Shell,
    /// The name of a new agent.
    AgentName,
    /// The program of a new agent and its arguments.
    AgentCommand,
}

/// What happened in the settings.
#[derive(Debug, Clone)]
pub enum Event {
    /// Show another part.
    Show(Section),
    /// Text was typed in a field.
    Typed(Field, String),
    /// Enter was pressed in a field, or its button clicked.
    Submit(Field),
    /// Save this.
    Change(Change),
    /// Wait for the new shortcut of an action.
    Record(Action),
    /// Read the specifications again.
    ReadSpecs,
    /// Copy the path of the folder with the user's specifications.
    CopySpecsPath,
    /// Remove an agent.
    RemoveAgent(Agent),
    /// A key was pressed.
    Key(Key, Modifiers),
    /// Close the settings.
    Close,
}

/// What the window does after an event.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Nothing.
    Stay,
    /// Read the specifications again.
    ReadSpecs,
    /// Copy the path of the folder with the specifications.
    CopySpecsPath,
    /// Save a change.
    Save(Change),
    /// Close the settings.
    Close,
}

/// The state of the settings while they are open.
#[derive(Debug)]
pub struct Settings {
    section: Section,
    font: String,
    shell: String,
    agent_name: String,
    agent_command: String,
    recording: Option<Action>,
    /// The change being saved adds the agent written in the fields.
    adding: bool,
    error: Option<String>,
}

impl Settings {
    /// The settings, with the fields as `config` says.
    pub fn new(config: &Config) -> Self {
        Self {
            section: Section::Appearance,
            font: config.font.family.clone().unwrap_or_default(),
            shell: config.shell.as_ref().map(command_line).unwrap_or_default(),
            agent_name: String::new(),
            agent_command: String::new(),
            recording: None,
            adding: false,
            error: None,
        }
    }

    /// Whether the next keys are a new shortcut.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Whether a saved change worked, or why not.
    pub fn saved(&mut self, result: Result<(), String>) {
        if result.is_ok() && std::mem::take(&mut self.adding) {
            self.agent_name.clear();
            self.agent_command.clear();
        }
        self.adding = false;
        self.error = result.err();
    }

    /// The configuration changed outside of the settings: the fields the
    /// user is not changing follow it.
    pub fn follow(&mut self, old: &Config, new: &Config) {
        let fresh = Self::new(new);
        let before = Self::new(old);
        if self.font == before.font {
            self.font = fresh.font;
        }
        if self.shell == before.shell {
            self.shell = fresh.shell;
        }
    }

    /// Handles an event, with the settings in effect.
    pub fn update(&mut self, event: Event, config: &Config) -> Outcome {
        match event {
            Event::Show(section) => {
                self.section = section;
                self.recording = None;
                self.error = None;
            }
            Event::Typed(field, text) => {
                let text = text.chars().filter(|ch| !ch.is_control());
                *self.field(field) = text.take(MAX_FIELD).collect();
            }
            Event::Submit(field) => return self.submit(field, config),
            Event::Change(change) => {
                self.recording = None;
                return Outcome::Save(change);
            }
            Event::Record(action) => {
                self.recording = Some(action);
                self.error = None;
            }
            // Looked for, since the list may have changed since it was shown.
            Event::RemoveAgent(gone) => {
                let mut agents = config.agents.clone();
                if let Some(index) = agents.iter().position(|agent| *agent == gone) {
                    agents.remove(index);
                    return Outcome::Save(Change::Agents(Some(agents)));
                }
            }
            Event::Key(key, modifiers) => return self.key(&key, modifiers),
            Event::ReadSpecs => return Outcome::ReadSpecs,
            Event::CopySpecsPath => return Outcome::CopySpecsPath,
            Event::Close => return Outcome::Close,
        }
        Outcome::Stay
    }

    fn field(&mut self, field: Field) -> &mut String {
        match field {
            Field::Font => &mut self.font,
            Field::Shell => &mut self.shell,
            Field::AgentName => &mut self.agent_name,
            Field::AgentCommand => &mut self.agent_command,
        }
    }

    fn submit(&mut self, field: Field, config: &Config) -> Outcome {
        let text = self.field(field).trim().to_owned();
        match field {
            Field::Font => Outcome::Save(Change::FontFamily((!text.is_empty()).then_some(text))),
            // Saved as it is if it was not touched: not every argument can
            // be written on one line.
            Field::Shell if config.shell.as_ref().map(command_line).unwrap_or_default() == text => {
                Outcome::Stay
            }
            Field::Shell => match split_command(&text) {
                Ok(command) => Outcome::Save(Change::Shell(
                    command.map(|(program, args)| Shell { program, args }),
                )),
                Err(error) => self.refuse(error),
            },
            Field::AgentName | Field::AgentCommand => {
                let name = self.agent_name.trim().to_owned();
                match split_command(self.agent_command.trim()) {
                    Err(error) => self.refuse(error),
                    Ok(Some((program, args))) if !name.is_empty() => {
                        let mut agents = config.agents.clone();
                        self.adding = true;
                        agents.push(Agent {
                            name,
                            program,
                            args,
                        });
                        Outcome::Save(Change::Agents(Some(agents)))
                    }
                    Ok(_) => self.refuse("An agent needs a name and a command"),
                }
            }
        }
    }

    fn refuse(&mut self, error: &str) -> Outcome {
        self.error = Some(error.to_owned());
        Outcome::Stay
    }

    fn key(&mut self, key: &Key, modifiers: Modifiers) -> Outcome {
        let Some(action) = self.recording else {
            return match key {
                Key::Named(Named::Escape) => Outcome::Close,
                _ => Outcome::Stay,
            };
        };
        if *key == Key::Named(Named::Escape) && modifiers.is_empty() {
            self.recording = None;
            return Outcome::Stay;
        }
        // A modifier on its own is the start of a shortcut.
        let Some(chord) = bindings::chord(key, modifiers) else {
            return Outcome::Stay;
        };
        // The same rules as in the file.
        match woop_config::KeyChord::parse(&chord.label(false)) {
            Ok(chord)
                if !crate::keys::takes_effect(
                    Shortcuts::platform(),
                    action,
                    chord,
                    key,
                    modifiers,
                ) =>
            {
                let label = chord.label(false);
                self.refuse(&format!("{label} always does something else"))
            }
            Ok(chord) => {
                self.recording = None;
                Outcome::Save(Change::Key(action, Shortcut::Chord(chord)))
            }
            Err(reason) => {
                let label = chord.label(false);
                self.refuse(&format!("{label} {reason}"))
            }
        }
    }
}

/// A program and its arguments on one line; quoted where needed.
fn command_line(shell: &Shell) -> String {
    let quoted = |text: &String| {
        if text.is_empty() || text.contains(char::is_whitespace) || text.contains('"') {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text.clone()
        }
    };
    let parts: Vec<_> = std::iter::once(&shell.program)
        .chain(&shell.args)
        .map(quoted)
        .collect();
    parts.join(" ")
}

/// A program and its arguments from one line, separated by spaces, with
/// double quotes around those that hold spaces; inside them, two are one.
/// `None` if it is empty.
fn split_command(line: &str) -> Result<Option<(String, Vec<String>)>, &'static str> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.next_if_eq(&'"').is_some() => {
                word.get_or_insert_default().push('"');
            }
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            ch if ch.is_whitespace() && !quoted => words.extend(word.take()),
            ch => word.get_or_insert_default().push(ch),
        }
    }
    if quoted {
        return Err("A quote is not closed");
    }
    words.extend(word);
    let mut words = words.into_iter();
    Ok(words.next().map(|program| (program, words.collect())))
}

/// Draws the settings.
pub fn view<'a>(
    settings: &'a Settings,
    config: &'a Config,
    keys: &'a Bindings,
    specs: &'a Specs,
    style: Style,
) -> Element<'a, Message> {
    let sections = [
        (Section::Appearance, Icon::Theme, "Appearance"),
        (Section::Terminal, Icon::Terminal, "Terminal"),
        (Section::Agents, Icon::Agent, "Agents"),
        (Section::Completions, Icon::List, "Completions"),
        (Section::Shortcuts, Icon::Keyboard, "Shortcuts"),
    ];
    let links = sections.into_iter().map(|(section, icon, name)| {
        let chosen = settings.section == section;
        let (name, color) = if chosen {
            (ui::title(name, style.text), style.text)
        } else {
            (ui::label(name, ui::TEXT, style.muted), style.muted)
        };
        let name = row![icon.view(16.0, color), name]
            .spacing(10)
            .align_y(alignment::Vertical::Center);
        button(name)
            .on_press(send(Event::Show(section)))
            .width(Length::Fill)
            .padding([7.0, 10.0])
            .style(ui::row_style(style, chosen))
            .into()
    });
    let links = column(links).spacing(2).width(170);
    let content = match settings.section {
        Section::Appearance => appearance(settings, config, style),
        Section::Terminal => terminal(settings, style),
        Section::Agents => agents(settings, config, style),
        Section::Completions => completions(specs, style),
        Section::Shortcuts => shortcuts(settings, config, keys, style),
    };
    let mut page = column![content].spacing(16);
    if let Some(error) = &settings.error {
        // May quote the file; the configuration cleans what it quotes.
        page = page.push(ui::label(
            glyphs::drawable_line(error, ui::font()),
            ui::TEXT,
            style.failure,
        ));
    }
    let page = container(page).max_width(640.0).padding(Padding {
        right: 16.0,
        bottom: 24.0,
        ..Padding::ZERO
    });
    let head = row![
        ui::heading("Settings", style.text),
        Space::new().width(Length::Fill),
        ui::icon_button(Icon::Close, "Close the settings", style, send(Event::Close)),
    ]
    .align_y(alignment::Vertical::Center);
    let body = row![
        links,
        scrollable(page)
            .direction(ui::scroll_down())
            .style(ui::scroll_style(style))
            .width(Length::Fill)
            .height(Length::Fill)
    ]
    .spacing(28);
    container(column![head, body].spacing(20))
        .padding([18.0, 22.0])
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn send(event: Event) -> Message {
    Message::Settings(event)
}

/// Settings that go together (ADR 0065): a small heading, then a card with
/// a hairline between each of them.
fn group<'a>(
    name: Option<&'a str>,
    rows: Vec<Element<'a, Message>>,
    style: Style,
) -> Element<'a, Message> {
    let mut card = column![];
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            card = card.push(
                container(Space::new().width(Length::Fill).height(1))
                    .style(ui::surface(style.line, style.line, 0.0)),
            );
        }
        card = card.push(container(row).padding([10.0, 14.0]).width(Length::Fill));
    }
    let card = container(card).width(Length::Fill).style(ui::surface(
        style.card,
        style.line,
        ui::PANEL_RADIUS,
    ));
    let mut group = column![].spacing(6);
    if let Some(name) = name {
        group = group.push(
            container(ui::label(name, ui::SMALL, style.muted)).padding(Padding {
                left: 4.0,
                ..Padding::ZERO
            }),
        );
    }
    group.push(card).into()
}

/// The heading of a section's page.
fn page_title<'a>(name: &'a str, style: Style) -> Element<'a, Message> {
    ui::heading(name, style.text)
}

/// A setting: its name, what it does, and what changes it.
fn setting<'a>(
    name: &'a str,
    about: &'a str,
    style: Style,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let words = column![
        ui::title(name, style.text),
        ui::label(about, ui::SMALL, style.muted)
    ]
    .spacing(2);
    row![
        container(words).width(Length::Fill).clip(true),
        control.into()
    ]
    .spacing(16)
    .align_y(alignment::Vertical::Center)
    .into()
}

/// A text field, `width` wide.
fn field<'a>(
    hint: &str,
    value: &str,
    field: Field,
    width: impl Into<Length>,
    style: Style,
) -> Element<'a, Message> {
    text_input(hint, value)
        .on_input(move |text| send(Event::Typed(field, text)))
        .on_submit(send(Event::Submit(field)))
        .font(ui::font())
        .size(ui::TEXT)
        .padding([6.0, 10.0])
        .width(width)
        .style(move |_theme, status| {
            let focused = matches!(status, text_input::Status::Focused { .. });
            text_input::Style {
                background: Background::Color(style.card),
                border: Border {
                    color: if focused { style.accent } else { style.line },
                    width: 1.0,
                    radius: ui::RADIUS.into(),
                },
                icon: style.muted,
                placeholder: style.muted,
                value: style.text,
                selection: style.chosen,
            }
        })
        .into()
}

fn small_button<'a>(
    name: &str,
    event: impl Into<Option<Event>>,
    style: Style,
) -> Element<'a, Message> {
    let event = event.into();
    let color = if event.is_some() {
        style.text
    } else {
        style.muted
    };
    button(ui::label(name.to_owned(), ui::SMALL, color))
        .on_press_maybe(event.map(send))
        .padding([5.0, 10.0])
        .style(move |theme, status| button::Style {
            border: Border {
                color: style.line,
                width: 1.0,
                radius: ui::RADIUS.into(),
            },
            ..ui::row_style(style, false)(theme, status)
        })
        .into()
}

fn toggle<'a>(on: bool, change: fn(bool) -> Change, style: Style) -> Element<'a, Message> {
    toggler(on)
        .on_toggle(move |on| send(Event::Change(change(on))))
        .size(18)
        .style(move |_theme, status| {
            let on = matches!(
                status,
                toggler::Status::Active { is_toggled: true }
                    | toggler::Status::Hovered { is_toggled: true }
            );
            toggler::Style {
                background: Background::Color(if on { style.accent } else { style.chosen }),
                background_border_width: 0.0,
                background_border_color: style.line,
                foreground: Background::Color(if on { style.panel } else { style.muted }),
                foreground_border_width: 0.0,
                foreground_border_color: style.line,
                text_color: None,
                border_radius: None,
                padding_ratio: 0.15,
            }
        })
        .into()
}

fn appearance<'a>(
    settings: &'a Settings,
    config: &'a Config,
    style: Style,
) -> Element<'a, Message> {
    let cards = Colors::all().map(|(name, colors)| {
        theme_card(name, &Palette::from(&colors), config.theme == name, style)
    });
    let size = config.font.size;
    // At a limit the button does nothing, and shows it.
    let limited = |name: &str, size: f32| {
        let there = woop_config::FONT_SIZES.contains(&size);
        small_button(
            name,
            there.then_some(Event::Change(Change::FontSize(size))),
            style,
        )
    };
    let sizes = row![
        limited("-", size - 1.0),
        ui::label(format!("{size}"), ui::TEXT, style.text),
        limited("+", size + 1.0),
    ]
    .spacing(10)
    .align_y(alignment::Vertical::Center);
    let mut behaviour = vec![
        setting(
            "Animations",
            "Short movements when menus open",
            style,
            toggle(config.animations, Change::Animations, style),
        ),
        setting(
            "Open the last sessions",
            "Terminals, with their folders and splits, when Woop starts",
            style,
            toggle(config.restore, Change::Restore, style),
        ),
    ];
    if notify::AVAILABLE {
        behaviour.push(setting(
            "Desktop notifications",
            "When an agent needs you and Woop is in the background; Woop must be installed",
            style,
            toggle(config.notifications, Change::Notifications, style),
        ));
    }
    let theme = column![
        container(ui::label("Theme", ui::SMALL, style.muted)).padding(Padding {
            left: 4.0,
            ..Padding::ZERO
        }),
        row(cards).spacing(12).wrap().vertical_spacing(12),
    ]
    .spacing(6);
    column![
        page_title("Appearance", style),
        theme,
        group(
            Some("Text"),
            vec![
                setting(
                    "Terminal font",
                    "Leave it empty for JetBrains Mono, which comes with Woop",
                    style,
                    field("Font family", &settings.font, Field::Font, 200.0, style),
                ),
                setting("Font size", "From 6 to 72", style, sizes),
                setting(
                    "Line height",
                    "How tall each row is, from compact to airy",
                    style,
                    line_heights(config.font.line_height, style),
                ),
            ],
            style,
        ),
        group(Some("Behaviour"), behaviour, style),
    ]
    .spacing(20)
    .into()
}

/// Heights of a row the settings offer (ADR 0066); the file accepts any
/// from 1 to 2.
const LINE_HEIGHTS: [f32; 3] = [1.2, 1.4, 1.6];

/// The heights of a row to choose from, the one in use marked.
fn line_heights<'a>(current: f32, style: Style) -> Element<'a, Message> {
    let choices = LINE_HEIGHTS.map(|height| {
        let chosen = (height - current).abs() < 0.05;
        let color = if chosen { style.text } else { style.muted };
        button(ui::label(format!("{height:.1}"), ui::SMALL, color))
            .on_press(send(Event::Change(Change::LineHeight(height))))
            .padding([5.0, 12.0])
            .style(move |theme, status| button::Style {
                background: chosen.then_some(Background::Color(style.chosen)),
                border: Border {
                    color: if chosen { style.accent } else { style.line },
                    width: 1.0,
                    radius: ui::RADIUS.into(),
                },
                ..ui::row_style(style, false)(theme, status)
            })
            .into()
    });
    row(choices).spacing(6).into()
}

/// A theme as a small window drawn with its own colours.
fn theme_card<'a>(
    name: &'static str,
    palette: &Palette,
    chosen: bool,
    style: Style,
) -> Element<'a, Message> {
    let its = Style::from(palette);
    let bar = |width: f32, color| {
        container(Space::new().width(width).height(4)).style(ui::surface(color, color, 2.0))
    };
    let lines = column![
        row![bar(14.0, its.accent), bar(46.0, its.text)].spacing(5),
        bar(74.0, its.muted),
        row![bar(28.0, palette.ansi[2]), bar(34.0, its.muted)].spacing(5),
        row![bar(20.0, palette.ansi[1]), bar(26.0, palette.ansi[3])].spacing(5),
    ]
    .spacing(7);
    let panel = container(lines)
        .padding(9)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(ui::surface(its.panel, its.line, 5.0));
    let window = container(panel)
        .padding(Padding {
            top: 8.0,
            right: 5.0,
            bottom: 5.0,
            left: 24.0,
        })
        .width(Length::Fixed(150.0))
        .height(Length::Fixed(88.0))
        .style(ui::surface(its.chrome, its.line, ui::RADIUS));
    let mut title: String = name.to_owned();
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let color = if chosen { style.text } else { style.muted };
    button(column![window, ui::label(title, ui::TEXT, color)].spacing(6))
        .on_press(send(Event::Change(Change::Theme(name.to_owned()))))
        .padding(6)
        .style(move |theme, status| button::Style {
            border: Border {
                color: if chosen { style.accent } else { style.panel },
                width: 1.0,
                radius: ui::PANEL_RADIUS.into(),
            },
            ..ui::row_style(style, false)(theme, status)
        })
        .into()
}

fn terminal(settings: &Settings, style: Style) -> Element<'_, Message> {
    let control = row![
        field("Default shell", &settings.shell, Field::Shell, 260.0, style),
        small_button("Save", Event::Submit(Field::Shell), style),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    column![
        page_title("Terminal", style),
        group(
            Some("Shell"),
            vec![setting(
                "Shell",
                "Program and arguments, for new terminals",
                style,
                control,
            )],
            style,
        ),
        container(ui::label(
            "With arguments Woop does not know, the shell starts without its integration.",
            ui::SMALL,
            style.muted
        ))
        .padding(Padding {
            left: 4.0,
            ..Padding::ZERO
        }),
    ]
    .spacing(12)
    .into()
}

fn agents<'a>(settings: &'a Settings, config: &'a Config, style: Style) -> Element<'a, Message> {
    let mut list = Vec::new();
    for agent in &config.agents {
        let command = command_line(&Shell {
            program: agent.program.clone(),
            args: agent.args.clone(),
        });
        let words = column![
            ui::label(
                glyphs::drawable_name(&agent.name, ui::font()),
                ui::TEXT,
                style.text
            ),
            ui::label(
                glyphs::drawable_line(&command, ui::font()),
                ui::SMALL,
                style.muted
            )
        ]
        .spacing(1);
        list.push(
            row![
                Icon::Agent.view(16.0, style.muted),
                container(words).width(Length::Fill).clip(true),
                small_button("Remove", Event::RemoveAgent(agent.clone()), style),
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center)
            .into(),
        );
    }
    if list.is_empty() {
        list.push(ui::label("No agents", ui::TEXT, style.muted));
    }
    let add = row![
        field(
            "Name",
            &settings.agent_name,
            Field::AgentName,
            Length::FillPortion(2),
            style,
        ),
        field(
            "Command, such as claude --continue",
            &settings.agent_command,
            Field::AgentCommand,
            Length::FillPortion(3),
            style
        ),
        small_button("Add", Event::Submit(Field::AgentCommand), style),
    ]
    .spacing(8)
    .align_y(alignment::Vertical::Center);
    let restore = row![
        container(ui::label(
            "The agents Woop offers when none are set",
            ui::TEXT,
            style.text
        ))
        .width(Length::Fill),
        small_button(
            "Restore the default agents",
            Event::Change(Change::Agents(None)),
            style,
        ),
    ]
    .spacing(12)
    .align_y(alignment::Vertical::Center);
    column![
        page_title("Agents", style),
        group(Some("Agents"), list, style),
        group(
            Some("Add an agent"),
            vec![add.into(), restore.into()],
            style
        ),
    ]
    .spacing(20)
    .into()
}

/// The command specifications (ADR 0024): those in use, and what is wrong
/// with the user's files.
fn completions<'a>(specs: &'a Specs, style: Style) -> Element<'a, Message> {
    // Files give these texts, so they are drawn within the budget for
    // symbols (ADR 0034).
    let line = |text: &str, size: f32, color| {
        ui::label(glyphs::drawable_text(text, ui::font()), size, color)
    };
    let mut page = column![
        page_title("Completions", style),
        group(
            None,
            vec![setting(
                "Your specifications",
                "TOML files in the completions folder, next to config.toml",
                style,
                row![
                    small_button("Copy the folder's path", Event::CopySpecsPath, style),
                    small_button("Read again", Event::ReadSpecs, style),
                ]
                .spacing(8),
            )],
            style,
        )
    ]
    .spacing(20);
    if !specs.errors().is_empty() {
        let mut errors = Vec::new();
        for error in specs.errors() {
            // Whole, over as many lines as it takes.
            let letters: Vec<char> = error.chars().collect();
            let parts = letters
                .chunks(64)
                .map(|part| glyphs::drawable_text(&part.iter().collect::<String>(), ui::font()));
            let error: String = parts.collect();
            errors.push(
                iced::widget::text(error)
                    .font(ui::font())
                    .size(ui::SMALL)
                    .color(style.failure)
                    .into(),
            );
        }
        page = page.push(group(Some("Files that cannot be used"), errors, style));
    }
    let mut commands = Vec::new();
    for (command, source) in specs.list() {
        let unused = source == Source::Unused;
        let color = if unused { style.muted } else { style.text };
        let words = column![
            line(&command.name, ui::TEXT, color),
            line(&command.description, ui::SMALL, style.muted)
        ]
        .spacing(1);
        let color = if matches!(source, Source::Yours | Source::Replaces) {
            style.accent
        } else {
            style.muted
        };
        commands.push(
            row![
                container(words).width(Length::Fill).clip(true),
                ui::label(source.label(), ui::SMALL, color),
            ]
            .spacing(16)
            .align_y(alignment::Vertical::Center)
            .into(),
        );
    }
    page.push(group(Some("Commands"), commands, style)).into()
}

fn shortcuts<'a>(
    settings: &'a Settings,
    config: &'a Config,
    keys: &'a Bindings,
    style: Style,
) -> Element<'a, Message> {
    let lines = Action::ALL.into_iter().map(|action| {
        let recording = settings.recording == Some(action);
        let current = if recording {
            "Press the new shortcut".to_owned()
        } else {
            palette::shortcut(action, Shortcuts::platform(), keys)
                .unwrap_or_else(|| "None".to_owned())
        };
        let changed = config.keys.iter().any(|(changed, _)| *changed == action);
        let mut line = row![
            container(ui::label(palette::label(action), ui::TEXT, style.text))
                .width(Length::Fill)
                .clip(true),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center);
        if changed {
            let reset = Event::Change(Change::Key(action, Shortcut::Default));
            line = line.push(small_button("Reset", reset, style));
        }
        if recording {
            let remove = Event::Change(Change::Key(action, Shortcut::Removed));
            line = line.push(small_button("Remove", remove, style));
        }
        line.push(small_button(&current, Event::Record(action), style))
            .into()
    });
    column![
        page_title("Shortcuts", style),
        container(ui::label(
            "Click one and press the new keys. Escape leaves it as it was.",
            ui::SMALL,
            style.muted
        ))
        .padding(Padding {
            left: 4.0,
            ..Padding::ZERO
        }),
        group(None, lines.collect(), style),
    ]
    .spacing(12)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_in_arguments_are_written_back_as_they_were() {
        for args in [
            vec!["plain", "with space"],
            vec!["say \"hi\"", "\"", "\"\""],
            vec!["", "a\"b", "tab\there"],
        ] {
            let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
            let shell = Shell {
                program: "C:\\a b\\sh.exe".into(),
                args: args.clone(),
            };
            let line = command_line(&shell);
            let read = split_command(&line).expect("valid").expect("a program");
            assert_eq!(read, (shell.program, args), "{line}");
        }
    }

    #[test]
    fn fields_follow_a_change_made_by_hand_unless_they_are_being_changed() {
        let font = |name: &str| {
            let mut config = Config::default();
            config.font.family = Some(name.to_owned());
            config
        };
        let mut settings = Settings::new(&font("One"));
        settings.follow(&font("One"), &font("Two"));
        assert_eq!(settings.font, "Two");
        settings.update(Event::Typed(Field::Font, "Thr".into()), &font("Two"));
        settings.follow(&font("Two"), &font("Four"));
        assert_eq!(settings.font, "Thr");
    }

    use woop_config::{ChordKey, KeyChord};

    #[test]
    fn commands_are_split_and_joined_alike() {
        let split = |line| split_command(line).expect("valid");
        assert_eq!(split("   "), None);
        let (program, args) = split("\"C:\\Program Files\\x.exe\" -a  \"b c\" \"\"").expect("some");
        assert_eq!(program, "C:\\Program Files\\x.exe");
        assert_eq!(args, ["-a", "b c", ""]);
        let shell = Shell { program, args };
        let (program, args) = split(&command_line(&shell)).expect("some");
        assert_eq!(Shell { program, args }, shell);
        assert!(split_command("a \"b").is_err());
    }

    #[test]
    fn a_shortcut_is_recorded_from_the_keys() {
        let config = Config::default();
        let mut settings = Settings::new(&config);
        let press = |settings: &mut Settings, key: Key, modifiers| {
            settings.update(Event::Key(key, modifiers), &config)
        };
        let letter = || Key::Character("Y".into());
        // Not while nothing is recorded.
        let both = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(press(&mut settings, letter(), both), Outcome::Stay);
        settings.update(Event::Record(Action::Paste), &config);
        // A key that types is refused, with a reason, and it goes on.
        assert_eq!(
            press(&mut settings, letter(), Modifiers::empty()),
            Outcome::Stay
        );
        assert!(settings.error.is_some());
        let chord = KeyChord::ctrl(ChordKey::Char('y')).shift();
        assert_eq!(
            press(&mut settings, letter(), both),
            Outcome::Save(Change::Key(Action::Paste, Shortcut::Chord(chord)))
        );
        // Escape ends a recording first, and then the settings.
        settings.update(Event::Record(Action::Paste), &config);
        let escape = || Key::Named(Named::Escape);
        let none = Modifiers::empty();
        assert_eq!(press(&mut settings, escape(), none), Outcome::Stay);
        assert_eq!(press(&mut settings, escape(), none), Outcome::Close);
    }

    #[test]
    fn agents_are_added_and_removed() {
        let config = Config::default();
        let mut settings = Settings::new(&config);
        assert_eq!(
            settings.update(Event::Submit(Field::AgentName), &config),
            Outcome::Stay
        );
        settings.update(
            Event::Typed(Field::AgentName, "My\u{7} agent".into()),
            &config,
        );
        settings.update(
            Event::Typed(Field::AgentCommand, "claude --continue".into()),
            &config,
        );
        let Outcome::Save(Change::Agents(Some(agents))) =
            settings.update(Event::Submit(Field::AgentName), &config)
        else {
            panic!("not saved");
        };
        assert_eq!(agents.len(), config.agents.len() + 1);
        let added = agents.last().expect("added");
        assert_eq!(
            (added.name.as_str(), added.program.as_str()),
            ("My agent", "claude")
        );
        assert_eq!(
            settings.update(
                Event::RemoveAgent(Agent {
                    name: "gone".into(),
                    program: "gone".into(),
                    args: Vec::new(),
                }),
                &config
            ),
            Outcome::Stay
        );
    }
}
