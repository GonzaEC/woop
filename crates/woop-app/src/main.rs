//! Woop application entry point: the window, its tabs and their panes
//! (ADR 0019).

// The optimized version opens without a console of its own behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activity;
mod bindings;
mod blocklist;
mod bounded;
mod completion;
mod editor;
mod gate;
mod glyphs;
mod history;
mod ime;
mod keeper;
mod keys;
mod lookup;
mod notify;
mod palette;
mod pane;
mod paste;
mod programs;
mod settings;
mod shell_history;
mod sidebar;
mod specs;
mod syntax;
mod tabs;
mod theme;
mod titlebar;
mod ui;
mod view;
mod welcome;

#[cfg(test)]
mod robustness;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iced::futures::channel::mpsc::{self, UnboundedSender};
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::widget::pane_grid::{self, PaneGrid};
use iced::widget::{button, column, container, keyed_column, mouse_area, row, stack, text};
use iced::{Background, Element, Length, Subscription, Task, keyboard};
use woop_term::{ShellCommand, TerminalSize, shell_integration};

use bindings::Bindings;
use history::History;
use keys::{Direction, KeyAction, WorkspaceAction};
use palette::{Command, Outcome, Palette as CommandPalette};
use pane::{Pane, PaneCommand, PaneId};
use tabs::{Removed, SessionKind, Tab, Tabs};
use theme::Palette;
use view::Metrics;
use woop_config::Config;
use woop_config::state::{Archived, Layout, State};

const INITIAL_SIZE: TerminalSize = TerminalSize {
    rows: 30,
    cols: 100,
};
const APP_NAME: &str = "Woop";

/// On Linux, the name the menu of applications knows Woop by, so that its
/// windows are shown as its own.
#[cfg(target_os = "linux")]
fn platform_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific {
        application_id: "woop".to_owned(),
        ..Default::default()
    }
}

/// On Windows 11, rounded corners and the system's shadow for the window,
/// which draws its own frame (ADR 0062). Earlier versions keep square
/// corners.
#[cfg(windows)]
fn platform_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific {
        corner_preference: iced::window::settings::platform::CornerPreference::Round,
        undecorated_shadow: true,
        ..Default::default()
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn platform_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific::default()
}

fn main() -> iced::Result {
    ui::load_fonts();
    iced::application(Woop::new, Woop::update, Woop::view)
        .title(Woop::title)
        .subscription(Woop::subscription)
        .window(iced::window::Settings {
            size: saved_state()
                .window
                .map_or(iced::Size::new(1100.0, 700.0), iced::Size::from),
            min_size: Some(iced::Size::new(480.0, 320.0)),
            position: iced::window::Position::Centered,
            icon: ui::window_icon(),
            decorations: !titlebar::OWN_FRAME,
            exit_on_close_request: false,
            platform_specific: platform_window(),
            ..iced::window::Settings::default()
        })
        .default_font(ui::font())
        .run()
}

/// Where the configuration is. Tests have none: the user's is theirs.
fn config_path() -> Option<std::path::PathBuf> {
    woop_config::path().filter(|_| !cfg!(test))
}

/// Where what is remembered is. Tests have none, so that they neither
/// depend on the user's sessions nor write over them.
fn state_path() -> Option<std::path::PathBuf> {
    woop_config::state::path().filter(|_| !cfg!(test))
}

/// Where the user's specifications are. Tests have none.
fn specs_dir() -> Option<std::path::PathBuf> {
    woop_config::spec::user_dir().filter(|_| !cfg!(test))
}

/// What the last run remembered.
fn saved_state() -> State {
    state_path()
        .and_then(|path| woop_config::state::load(&path))
        .unwrap_or_default()
}

/// Messages handled by the window.
#[derive(Debug, Clone)]
pub enum Message {
    /// The output listener is running; sessions can be started.
    ListenerReady(UnboundedSender<PaneId>),
    /// A pane's shell produced output.
    Output(PaneId),
    /// The listener of notifications is running.
    NotifyReady(UnboundedSender<u64>),
    /// The notification of this tab was clicked.
    Notified(u64),
    /// A message for one pane.
    Pane(PaneId, pane::Message),
    /// A pane of the shown tab was clicked.
    PaneClicked(pane_grid::Pane),
    /// The split between two panes was dragged.
    PaneResized(pane_grid::ResizeEvent),
    /// A tab was clicked.
    SelectTab(u64),
    /// The configuration file changed on disk.
    ConfigChanged,
    /// A key was pressed while the command palette is open.
    PaletteKey(keyboard::Key, keyboard::Modifiers, Option<String>),
    /// A command was clicked in the command palette.
    PaletteRun(Command),
    /// A key was pressed while the list of commands is open.
    BlocksKey(keyboard::Key, keyboard::Modifiers, Option<String>),
    /// A command of the list was clicked.
    BlocksGo(u64),
    /// Whether to list only the commands that failed.
    BlocksFailed(bool),
    /// A click outside the list of commands.
    BlocksClose,
    /// The next session of the last run is opened.
    RestoreNext,
    /// A key was pressed while the question about a paste is open; whether it
    /// is held down.
    PasteKey(keyboard::Key, bool),
    /// The text asked about is pasted.
    PasteConfirm,
    /// The text asked about is not pasted.
    PasteCancel,
    /// The command palette was dismissed with a click outside it.
    PaletteClose,
    /// The sidebar's New terminal was clicked.
    NewTabClicked,
    /// The installed agents were found (ADR 0031): the search they answer,
    /// and the agents whose program is in `PATH`.
    AgentsFound(u64, Vec<woop_config::Agent>),
    /// An agent of the sidebar's menu was chosen: the search that listed it
    /// and its place in that list.
    NewAgent(u64, usize),
    /// The sidebar's New agent was clicked: show or hide the agents.
    ToggleAgentMenu,
    /// Time passed while symbols wait to be shaped (ADR 0034).
    GlyphTick,
    /// The title bar's search was clicked: open the command palette.
    OpenPalette,
    /// The title bar's sidebar button was clicked.
    SidebarClicked,
    /// The title bar was pressed: the window follows the mouse.
    WindowDrag,
    /// An edge of the window was pressed: it follows the mouse.
    WindowResize(iced::window::Direction),
    /// The window's minimize button was clicked.
    WindowMinimize,
    /// The window's maximize button, or the title bar, was clicked.
    WindowMaximize,
    /// The window's close button was clicked.
    WindowClose,
    /// A key was pressed while the search is open.
    SearchKey(keyboard::Key, keyboard::Modifiers, Option<String>),
    /// Go to the previous (negative) or next match.
    SearchGo(i32),
    /// The search's close button was clicked.
    SearchClose,
    /// The title bar's settings button was clicked.
    SettingsClicked,
    /// Something happened in the settings.
    Settings(settings::Event),
    /// A key that may be held was released.
    KeyReleased(keyboard::key::Named),
    /// Ctrl+M or Ctrl+J, which submit as Enter does, was released.
    SubmitReleased,
    /// A key that may be held was pressed.
    KeyPressed(keyboard::key::Named),
    /// Escape was pressed while the session's menu is open.
    SessionMenuEscape,
    /// Time to draw the next step of a movement.
    Frame,
    /// The window got or lost the focus.
    WindowFocused(bool),
    /// A theme was picked in the welcome of the first start.
    WelcomeTheme(&'static str),
    /// The welcome of the first start is closed.
    WelcomeClose,
    /// A key pressed while the welcome is shown.
    WelcomeKey(keyboard::Key),
    /// The dots of a tab's session, at this place, were clicked.
    SessionMenu(u64, iced::Point),
    /// A click outside the session's menu.
    SessionMenuClose,
    /// Something was chosen in the session's menu.
    SessionAction(sidebar::SessionAction),
    /// The list of sessions was scrolled to here.
    SidebarScrolled(f32),
    /// The window, of this size, is maximized or not.
    WindowMaximized(iced::Size, bool),
    /// The window has this size now.
    WindowSized(iced::Size),
    /// A key was pressed while a session is renamed.
    RenameKey(keyboard::Key, Option<String>),
    /// A click outside: keep the name typed.
    RenameDone,
    /// The sidebar lists only these sessions.
    SidebarFilter(sidebar::Filter),
    /// The search of the sidebar was clicked.
    SessionSearchOpen,
    /// A key was pressed while the sessions are searched.
    SessionSearchKey(keyboard::Key, Option<String>),
    /// A click outside: the search ends.
    SessionSearchClose,
    /// The list of archived sessions was opened or closed.
    ToggleArchived,
    /// An archived session was chosen: it opens again. Carried whole, so
    /// that a click meant for one never acts on another that took its place.
    RestoreArchived(Archived),
    /// The folder of an archived session was looked for: it opens there,
    /// or in the home folder if it is gone.
    ArchivedChecked(Archived, Option<std::path::PathBuf>),
    /// An archived session is forgotten.
    ForgetArchived(Archived),
    /// The sidebar's edge was pressed: its width follows the mouse.
    SidebarGrab,
    /// The mouse moved to this position while the edge is held.
    SidebarDrag(f32),
    /// The sidebar's edge was let go.
    SidebarDrop,
    /// Time passed while an agent works: it may be waiting now (ADR 0033).
    ActivityTick,
    /// A shell's history file was read (ADR 0023).
    ShellHistory(shell_integration::Shell, Arc<[String]>),
    /// The command specifications were read (ADR 0024), with the reasons
    /// any of the user's files could not be used.
    SpecsLoaded(u64, Arc<specs::Specs>, Option<String>),
}

/// Most different font family names kept during one run (ADR 0020).
const MAX_FONT_NAMES: usize = 32;

/// How often the configuration file is checked for changes (ADR 0020).
const CONFIG_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

/// An open search.
struct Search {
    /// The pane searched.
    pane: PaneId,
    /// The text looked for.
    text: String,
    /// What was found last.
    found: woop_term::Found,
}

/// An open session menu.
struct SessionMenu {
    /// The session, by its tab's id.
    tab: u64,
    /// Where its dots are.
    place: iced::Point,
    /// Closing or archiving was chosen while something runs: it has to be
    /// chosen again.
    confirm: Option<sidebar::SessionAction>,
}

/// Which panes print now, to share among them the time that is not for the
/// one with the focus (ADR 0054).
#[derive(Debug, Default)]
struct Printing(Vec<(PaneId, std::time::Instant)>);

impl Printing {
    /// Time of each round for panes without the focus, together.
    const TOGETHER: std::time::Duration = std::time::Duration::from_millis(4);

    /// How long one that is not shown may take, whatever the others do.
    const HIDDEN: std::time::Duration = std::time::Duration::from_millis(1);

    /// Pane `id` printed: how long applying it may take.
    fn limit(
        &mut self,
        id: PaneId,
        focused: bool,
        shown: bool,
        now: std::time::Instant,
    ) -> std::time::Duration {
        const RECENT: std::time::Duration = std::time::Duration::from_millis(100);
        if focused {
            return Self::TOGETHER;
        }
        self.0
            .retain(|&(one, at)| one != id && now.saturating_duration_since(at) < RECENT);
        self.0.push((id, now));
        let each = Self::TOGETHER / u32::try_from(self.0.len()).unwrap_or(u32::MAX);
        if shown { each } else { each.min(Self::HIDDEN) }
    }
}

/// How long panes must need more than there is before they keep less.
const SETTLED: std::time::Duration = std::time::Duration::from_secs(1);

/// Lines of scrollback each pane keeps, when there are panes of these
/// columns: together about as many cells as six full ones of 200 columns
/// (some 300 MB). Never less than 1,000.
fn history_lines(columns: impl Iterator<Item = u16>) -> usize {
    const CELLS: usize = 12_000_000;
    let columns: usize = columns.map(|columns| usize::from(columns.max(1))).sum();
    (CELLS / columns.max(1)).clamp(1_000, 10_000)
}

/// How long no key reaches a pane after the one that was typed into ended by
/// itself.
const QUIET: std::time::Duration = std::time::Duration::from_millis(700);

/// Keys that come within this of each other may be one that is held down.
const REPEAT: std::time::Duration = std::time::Duration::from_millis(120);

/// Longest time no key reaches a pane for that reason.
const MAX_QUIET: std::time::Duration = std::time::Duration::from_secs(5);

struct Woop {
    /// Sends a pane's id when its session has output; set once the
    /// listener runs.
    output: Option<UnboundedSender<PaneId>>,
    panes: HashMap<PaneId, Pane>,
    tabs: Tabs,
    next_id: PaneId,
    /// Commands submitted from any pane's editor.
    history: History,
    /// Shells whose history file has been asked for, read once each.
    histories_read: Vec<shell_integration::Shell>,
    palette: Palette,
    /// The keyboard shortcuts in effect (ADR 0021).
    bindings: Arc<Bindings>,
    metrics: Metrics,
    /// A pane whose command is still running was asked to close; asking
    /// again closes it.
    pending_close: Option<PaneId>,
    /// The settings in use (ADR 0020).
    config: Config,
    /// Why the configuration file could not be used, shown until fixed.
    config_error: Option<String>,
    /// Shortcuts of the configuration that never run.
    keys_error: Option<String>,
    /// Why the configured shell could not start, shown while the default
    /// shell is used instead.
    shell_error: Option<String>,
    /// Why some of the user's command specifications were not used.
    spec_error: Option<String>,
    /// The command specifications in effect (ADR 0024).
    specs: Arc<specs::Specs>,
    /// Counts reads of the specifications, so that only the latest applies.
    spec_loads: u64,
    /// Font family names given to iced, which keeps them for the whole
    /// program; each distinct name is kept once.
    font_names: Vec<&'static str>,
    /// The command palette, while it is open. It then takes every key.
    command_palette: Option<CommandPalette>,
    /// The list of commands, while it is open.
    block_list: Option<blocklist::BlockList>,
    /// What was pasted and would run, while the user is asked (ADR 0049). It
    /// then takes every key.
    asked_paste: Option<paste::Ask>,
    /// The welcome of the first start is shown (ADR 0067). It then takes
    /// every key.
    welcome: bool,
    /// Why the last theme picked in the welcome was not saved.
    welcome_error: Option<String>,
    /// The sessions sidebar is shown (ADR 0030).
    sidebar_open: bool,
    /// Width of the sidebar, in logical pixels.
    sidebar_width: f32,
    /// The sidebar's edge is held.
    sidebar_grabbed: bool,
    /// The session being renamed, by its tab's id, and the text so far. It
    /// then takes every key.
    renaming: Option<(u64, String)>,
    /// Which sessions the sidebar lists.
    sidebar_filter: sidebar::Filter,
    /// What is typed in the sidebar's search. It then takes every key.
    session_search: Option<String>,
    /// The sessions the user archived, the latest first (ADR 0061).
    archived: Vec<Archived>,
    /// The list of archived sessions is open.
    archived_open: bool,
    window_focused: bool,
    /// What the last run remembered, until it is opened.
    restoring: State,
    /// What the last time it was remembered looked like.
    remembered: (usize, usize, bool),
    /// The settings, while they are open in place of the panes.
    settings: Option<settings::Settings>,
    /// The search, while it is open. It then takes every key.
    search: Option<Search>,
    /// When the palette or menu that is open was opened.
    opened: Option<std::time::Instant>,
    window_size: iced::Size,
    /// Its size while it is not maximized, to open with the next time.
    normal_size: iced::Size,
    maximized: bool,
    /// How far the list of sessions is scrolled.
    sidebar_scrolled: f32,
    /// The session menu that is open. It then takes every key.
    session_menu: Option<SessionMenu>,
    /// The sessions that need the user, and those announced.
    asking: notify::Announcer,
    /// The pane that had the focus after the last message.
    had_focus: Option<PaneId>,
    /// Keys that may be held and are down.
    down: Vec<keyboard::key::Named>,
    /// Keys that closed a panel and are still held.
    held: Vec<keyboard::key::Named>,
    /// The session that was typed into ended: until then no key reaches
    /// the one that is shown in its place.
    quiet_until: Option<std::time::Instant>,
    /// What is shown in its place was not drawn yet: the time runs from then.
    quiet_unseen: bool,
    /// The panes that print now.
    printing: Printing,
    /// Lines of scrollback each pane keeps now.
    history_kept: usize,
    /// Since when they should keep less.
    shorter_since: Option<std::time::Instant>,
    /// Writes what is remembered.
    keeper: keeper::Keeper,
    /// Sessions of the last run still to be opened, with their place among
    /// them, the next one last.
    to_open: Vec<(usize, woop_config::state::Tab)>,
    /// Their directories that are still there.
    there: HashSet<std::path::PathBuf>,
    /// For each session opened again, its place among those.
    opened_from: HashMap<u64, usize>,
    /// When that ends however long keys go on coming.
    quiet_last: Option<std::time::Instant>,
    /// Where the programs of sessions are.
    programs: programs::Programs,
    /// Where clicks on notifications are sent.
    notified: Option<UnboundedSender<u64>>,
    /// The configured agents found installed (ADR 0031).
    agents: Vec<woop_config::Agent>,
    /// Counts searches for installed agents, so that only the latest applies.
    agent_searches: u64,
    /// The first search for installed agents has answered.
    agents_found: bool,
    /// An archived agent opened before that answer, and its folder.
    waiting_archived: Option<(Archived, Option<std::path::PathBuf>)>,
    /// The sidebar lists the agents to start.
    agent_menu_open: bool,
    /// Why the last agent could not start.
    agent_error: Option<String>,
    /// The pane focused when the palette opened: its commands act on that
    /// pane only.
    palette_target: Option<PaneId>,
}

impl Woop {
    fn new() -> Self {
        let mut woop = Self {
            output: None,
            panes: HashMap::new(),
            tabs: Tabs::default(),
            next_id: 0,
            history: History::default(),
            histories_read: Vec::new(),
            palette: Palette::default(),
            bindings: Arc::new(Bindings::default()),
            metrics: Metrics::measure(view::default_font(), woop_config::DEFAULT_FONT_SIZE),
            pending_close: None,
            config: Config::default(),
            config_error: None,
            keys_error: None,
            shell_error: None,
            spec_error: None,
            // Filled off the interface thread once the window runs.
            specs: Arc::default(),
            spec_loads: 0,
            font_names: Vec::new(),
            command_palette: None,
            block_list: None,
            asked_paste: None,
            welcome: false,
            welcome_error: None,
            palette_target: None,
            sidebar_open: true,
            sidebar_width: sidebar::WIDTH,
            sidebar_grabbed: false,
            renaming: None,
            sidebar_filter: sidebar::Filter::All,
            session_search: None,
            archived: Vec::new(),
            archived_open: false,
            window_focused: true,
            restoring: State::default(),
            remembered: (0, 0, true),
            settings: None,
            opened: None,
            search: None,
            window_size: iced::Size::new(1100.0, 700.0),
            normal_size: iced::Size::new(1100.0, 700.0),
            maximized: false,
            sidebar_scrolled: 0.0,
            session_menu: None,
            asking: notify::Announcer::default(),
            had_focus: None,
            down: Vec::new(),
            held: Vec::new(),
            quiet_until: None,
            quiet_unseen: false,
            printing: Printing::default(),
            history_kept: 10_000,
            shorter_since: None,
            keeper: keeper::Keeper::default(),
            to_open: Vec::new(),
            there: HashSet::new(),
            opened_from: HashMap::new(),
            quiet_last: None,
            programs: programs::Programs::default(),
            notified: None,
            agents: Vec::new(),
            agent_searches: 0,
            agents_found: false,
            waiting_archived: None,
            agent_menu_open: false,
            agent_error: None,
        };
        woop.reload_config();
        let mut state = saved_state();
        if let Some((width, shown)) = state.sidebar {
            woop.sidebar_width = width;
            woop.sidebar_open = shown;
        }
        if let Some((width, height)) = state.window {
            woop.window_size = iced::Size::new(width, height);
            woop.normal_size = woop.window_size;
        }
        // Archived by the user: kept whether or not sessions are restored.
        woop.archived = std::mem::take(&mut state.archived);
        woop.welcome = !state.welcomed && !cfg!(test);
        if woop.config.restore {
            woop.restoring = state;
        }
        woop
    }

    /// Reads the configuration file again. A file that cannot be used
    /// leaves the current settings in place and is reported; a missing file
    /// means the defaults.
    fn reload_config(&mut self) {
        self.programs.forget();
        let Some(path) = config_path() else {
            return;
        };
        match woop_config::load(&path) {
            Ok(config) => {
                self.config_error = None;
                self.apply_config(config.unwrap_or_default());
            }
            Err(error) => self.config_error = Some(error.to_string()),
        }
    }

    /// Applies settings: colours and the font at once to every pane, the
    /// shell to panes opened from now on.
    fn apply_config(&mut self, config: Config) {
        if config == self.config {
            return;
        }
        if let Some(settings) = &mut self.settings {
            settings.follow(&self.config, &config);
        }
        self.keys_error = bindings::problems(keys::Shortcuts::platform(), &config.keys);
        self.palette = Palette::from(&config.colors);
        self.bindings = Arc::new(Bindings::new(keys::Shortcuts::platform(), &config.keys));
        let font = config
            .font
            .family
            .as_deref()
            .and_then(|family| self.font_name(family))
            .map_or_else(view::default_font, iced::Font::with_name);
        self.metrics = Metrics::measure_with(font, config.font.size, config.font.line_height);
        glyphs::forget();
        for pane in self.panes.values_mut() {
            pane.restyle(self.metrics, Arc::clone(&self.bindings));
        }
        if config.shell != self.config.shell {
            // Checked again when the next pane starts.
            self.shell_error = None;
        }
        self.config = config;
    }

    /// The `'static` name iced needs for a font family, kept once per
    /// distinct name. After [`MAX_FONT_NAMES`] different names, new ones
    /// are not kept and the default font is used, so memory stays bounded.
    fn font_name(&mut self, family: &str) -> Option<&'static str> {
        if let Some(&name) = self.font_names.iter().find(|&&name| name == family) {
            return Some(name);
        }
        if self.font_names.len() >= MAX_FONT_NAMES {
            return None;
        }
        let name: &'static str = Box::leak(family.to_owned().into_boxed_str());
        self.font_names.push(name);
        Some(name)
    }

    fn title(&self) -> String {
        match self.focused().and_then(|id| self.panes.get(&id)?.title()) {
            Some(title) => format!("{title} - {APP_NAME}"),
            None => APP_NAME.to_owned(),
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.look();
        let task = self.handle(message);
        // Panes that open, close or change size share what is kept.
        // Those that were laid out: the size of others is only a guess.
        let columns = self.panes.values().filter(|pane| pane.is_laid_out());
        let wanted = history_lines(columns.map(|pane| pane.size().cols));
        let now = std::time::Instant::now();
        // Less only if it lasts: panes change size one after another.
        let more = wanted >= self.history_kept;
        let lasts = |since| now.saturating_duration_since(since) >= SETTLED;
        if more || lasts(*self.shorter_since.get_or_insert(now)) {
            self.history_kept = wanted;
            self.shorter_since = None;
        }
        let kept = self.history_kept;
        for pane in self.panes.values_mut() {
            pane.keep_history(kept);
        }
        // A list of completions does not outlive the focus of its pane.
        let focused = self.focused();
        if focused != self.had_focus {
            let before = std::mem::replace(&mut self.had_focus, focused);
            if let Some(pane) = before.and_then(|id| self.panes.get_mut(&id)) {
                pane.close_completion();
            }
        }
        // Whatever changed the shown tab, its panes are drawn next, from an
        // up-to-date snapshot.
        if let Some(tab) = self.tabs.shown() {
            for (_, id) in tab.grid.iter() {
                if let Some(pane) = self.panes.get_mut(id) {
                    pane.show();
                }
            }
        }
        if self.output.is_some() && !self.tabs.is_empty() && self.shape() != self.remembered {
            self.remember();
        }
        Task::batch([task, self.follow_attention()])
    }

    /// Whether `message` is a key that must reach no pane: the one that
    /// closed a panel, still held, or any soon after the session that was
    /// typed into ended by itself.
    fn drops_key(&self, message: &Message, now: std::time::Instant) -> bool {
        use keyboard::key::Named;
        let quiet = self.quiet_unseen || self.quiet_until.is_some_and(|until| now < until);
        let Message::Pane(_, message) = message else {
            return false;
        };
        let key = match message {
            // A request to close, or a click on what acts, was for the one
            // that ended.
            pane::Message::Key(
                KeyAction::Workspace(WorkspaceAction::ClosePane)
                | KeyAction::Command(Command::ClosePane),
            )
            | pane::Message::RunClicked
            | pane::Message::EditBlockCommand(_)
            | pane::Message::CompletionClicked(_)
            | pane::Message::PickFolder => return quiet,
            // Shortcuts of the window reach no session.
            pane::Message::Key(KeyAction::Workspace(_) | KeyAction::Command(_)) => return false,
            pane::Message::EditorPress(press) => match press.key {
                keyboard::Key::Named(key) => Some(key),
                _ => None,
            },
            // As each mode and modifier encodes them.
            pane::Message::Key(KeyAction::Input(bytes)) => match bytes.as_slice() {
                b"\r" | b"\n" | b"\r\n" | b"\x1b\r" | b"\x1b\n" => Some(Named::Enter),
                b"\x1b" | b"\x1b\x1b" => Some(Named::Escape),
                _ => None,
            },
            _ => None,
        };
        quiet && message.is_keyboard_input() || key.is_some_and(|key| self.held.contains(&key))
    }

    /// A key was dropped because the session typed into had ended: if it is
    /// held down more will come, so the wait goes on while they do.
    fn stay_quiet(&mut self, now: std::time::Instant) {
        if let (Some(until), Some(last)) = (self.quiet_until, self.quiet_last) {
            self.quiet_until = Some(until.max(now + REPEAT).min(last));
        }
    }

    /// Until `key`, which closed a panel, is released it reaches no pane:
    /// held down, it would go on into what is under the panel.
    fn hold(&mut self, key: keyboard::key::Named) {
        if !self.held.contains(&key) {
            self.held.push(key);
        }
    }

    /// Whether something takes every key, so none may reach a pane.
    fn takes_keys(&self) -> bool {
        self.overlay_open()
            || self.renaming.is_some()
            || self.session_search.is_some()
            || self.settings.is_some()
            || self.search.is_some()
    }

    /// Whether the agent of tab `tab` waits for the user, who has not seen
    /// it yet.
    fn needs_attention(&self, tab: &Tab, now: std::time::Instant) -> bool {
        self.panes
            .get(&tab.id)
            .and_then(Pane::activity)
            .is_some_and(|activity| activity.needs_attention(now))
    }

    /// The user sees the sessions shown: noted before and after each change,
    /// so that one watched until it was left is not taken for unseen.
    fn look(&mut self) {
        if !self.window_focused || self.settings.is_some() {
            return;
        }
        let shown: Vec<_> = self.shown_panes().collect();
        for id in shown {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.look();
            }
        }
    }

    /// After anything changed: the shown session is seen, and if another
    /// one came to need the user while the window is in the background, the
    /// system marks the window.
    fn follow_attention(&mut self) -> Task<Message> {
        // The search ends once another pane is used. If its own ended, it
        // keeps the keys until the user closes it: what they are typing is
        // not for whichever shell is shown next.
        if let Some(search) = &self.search
            && self.panes.contains_key(&search.pane)
            && self.focused() != Some(search.pane)
        {
            self.close_search();
        }
        // As with the search: a name being typed keeps the keys.
        if !self.sidebar_open {
            self.renaming = None;
        }
        self.look();
        let now = std::time::Instant::now();
        let asking: HashSet<u64> = self
            .tabs
            .iter()
            .filter(|tab| self.needs_attention(tab, now))
            .map(|tab| tab.id)
            .collect();
        let background = !self.window_focused;
        let wanted = background && self.config.notifications;
        let (more, announce) = self.asking.update(asking, wanted, now);
        if let Some(id) = announce {
            self.announce(id, now);
        }
        if !more || self.window_focused {
            return Task::none();
        }
        iced::window::latest().and_then(|window| {
            iced::window::request_user_attention(
                window,
                Some(iced::window::UserAttention::Informational),
            )
        })
    }

    /// Says on the desktop that the agent of tab `id` needs the user: which
    /// agent, and where it was started. Nothing the agent printed.
    fn announce(&mut self, id: u64, now: std::time::Instant) {
        let Some(sender) = self.notified.clone() else {
            return;
        };
        let tab = self.tabs.iter().find(|tab| tab.id == id);
        if let Some(Tab {
            kind: SessionKind::Agent {
                name, directory, ..
            },
            name: given,
            ..
        }) = tab
        {
            let name = given.as_ref().unwrap_or(name);
            let (title, line) = notify::text(name, directory.as_deref());
            notify::show(title, line, move || {
                let _ = sender.unbounded_send(id);
            });
            self.asking.announce(id, now);
        }
    }

    /// The user clicked the notification of tab `id`: shows it, if it is
    /// still there.
    fn notified(&mut self, id: u64) -> Task<Message> {
        // Its agent may have ended and left a shell in its tab.
        if self.panes.get(&id).and_then(Pane::activity).is_none() {
            return Task::none();
        }
        if self.tabs.index_of(id).is_none() {
            return Task::none();
        }
        self.command_palette = None;
        self.palette_target = None;
        self.block_list = None;
        self.asked_paste = None;
        self.session_menu = None;
        self.renaming = None;
        self.close_search();
        let show = Task::batch([
            self.handle(Message::SelectTab(id)),
            // Its tab may have the focus elsewhere, in a shell.
            self.focus_pane(id),
        ]);
        let window = iced::window::latest().and_then(|window| {
            Task::batch([
                iced::window::minimize(window, false),
                iced::window::gain_focus(window),
            ])
        });
        Task::batch([show, window])
    }

    /// Shows the next session that needs the user, after the shown one.
    fn next_attention(&mut self) -> Task<Message> {
        let now = std::time::Instant::now();
        let asks: Vec<bool> = self
            .tabs
            .iter()
            .map(|tab| self.needs_attention(tab, now))
            .collect();
        match next_asking(&asks, self.tabs.active()) {
            Some(index) => {
                // The agent, not a shell it is split with.
                let agent = self.tabs[index].id;
                let show = self.handle(Message::SelectTab(agent));
                Task::batch([show, self.focus_pane(agent)])
            }
            None => Task::none(),
        }
    }

    /// Opens the search of the focused pane, or goes back to the one open.
    fn open_search(&mut self) -> Task<Message> {
        if let Some(pane) = self.focused()
            && self.settings.is_none()
        {
            self.close_search();
            self.search = Some(Search {
                pane,
                text: String::new(),
                found: woop_term::Found::default(),
            });
        }
        Task::none()
    }

    fn close_search(&mut self) {
        if let Some(search) = self.search.take()
            && let Some(pane) = self.panes.get_mut(&search.pane)
        {
            pane.end_search();
        }
    }

    /// Goes to the previous (negative) or next match.
    fn search_go(&mut self, direction: i32) {
        if let Some(search) = &mut self.search
            && let Some(pane) = self.panes.get_mut(&search.pane)
        {
            search.found = pane.search(&search.text, direction);
        }
    }

    /// A key pressed while the search is open.
    fn search_key(
        &mut self,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
        typed: Option<&str>,
    ) -> Task<Message> {
        use keyboard::key::Named;
        let copies =
            keys::key_press(key, modifiers, None, &self.copy_context()) == Some(KeyAction::Copy);
        let Some(search) = &mut self.search else {
            return Task::none();
        };
        match key {
            keyboard::Key::Named(Named::Escape) => {
                self.hold(Named::Escape);
                self.close_search();
                return self.focus_current();
            }
            keyboard::Key::Named(Named::Enter) => {
                self.search_go(if modifiers.shift() { 1 } else { -1 });
            }
            keyboard::Key::Named(Named::ArrowUp) => self.search_go(-1),
            keyboard::Key::Named(Named::ArrowDown) => self.search_go(1),
            keyboard::Key::Named(Named::Backspace) => {
                search.text.pop();
                self.search_again();
            }
            _ if copies => {
                let pane = search.pane;
                if let Some(pane) = self.panes.get(&pane) {
                    return pane.copy_selection();
                }
            }
            _ if modifiers.control() || modifiers.logo() => {}
            _ => {
                let before = search.text.len();
                for ch in typed.unwrap_or_default().chars() {
                    let room = search.text.chars().count() < woop_term::MAX_QUERY_CHARS;
                    if room && !ch.is_control() && !completion::is_deceptive(ch) {
                        search.text.push(ch);
                    }
                }
                if search.text.len() != before {
                    self.search_again();
                }
            }
        }
        Task::none()
    }

    /// What to do with what an input method writes, if something that takes
    /// text is open.
    fn written(&self) -> Option<fn(String) -> Message> {
        fn key() -> (keyboard::Key, keyboard::Modifiers) {
            (keyboard::Key::Unidentified, keyboard::Modifiers::empty())
        }
        if self.asked_paste.is_some() || self.session_menu.is_some() {
            None
        } else if self.command_palette.is_some() {
            Some(|text| Message::PaletteKey(key().0, key().1, Some(text)))
        } else if self.block_list.is_some() {
            Some(|text| Message::BlocksKey(key().0, key().1, Some(text)))
        } else if self.renaming.is_some() {
            Some(|text| Message::RenameKey(key().0, Some(text)))
        } else if self.session_search.is_some() {
            Some(|text| Message::SessionSearchKey(key().0, Some(text)))
        } else if self.search.is_some() {
            Some(|text| Message::SearchKey(key().0, key().1, Some(text)))
        } else {
            None
        }
    }

    /// About where that text is, for the window of the input method.
    fn writing_place(&self) -> iced::Rectangle {
        let size = iced::Size::new(1.0, 20.0);
        let place = if self.overlay_open() {
            let left = (self.window_size.width - 560.0).max(0.0) / 2.0;
            iced::Point::new(left + 48.0, 62.0)
        } else if self.renaming.is_some() {
            iced::Point::new(40.0, 120.0)
        } else if self.session_search.is_some() {
            iced::Point::new(40.0, 96.0)
        } else {
            iced::Point::new((self.window_size.width - 380.0).max(0.0), 56.0)
        };
        iced::Rectangle::new(place, size)
    }

    /// The text changed: searched again from the latest output.
    fn search_again(&mut self) {
        if let Some(search) = &mut self.search
            && let Some(pane) = self.panes.get_mut(&search.pane)
        {
            search.found = pane.search_again(&search.text);
        }
    }

    /// The search's bar, over the top right of the panel.
    fn search_bar<'a>(&self, search: &Search, style: ui::Style) -> Element<'a, Message> {
        let text = if search.text.is_empty() {
            ui::label("Search in the output", ui::TEXT, style.muted)
        } else {
            let text = format!(
                "{}\u{2502}",
                glyphs::drawable_text(&search.text, ui::font())
            );
            ui::label(text, ui::TEXT, style.text)
        };
        let ended = !self.panes.contains_key(&search.pane);
        let count = match (search.text.is_empty(), search.found.total) {
            _ if ended => "Session ended".to_owned(),
            (true, _) => String::new(),
            (false, 0) => "No matches".to_owned(),
            (false, total) => format!("{} of {total}", search.found.index),
        };
        let bar = row![
            ui::Icon::Search.view(15.0, style.muted),
            container(text).width(Length::Fixed(190.0)).clip(true),
            ui::label(count, ui::SMALL, style.muted),
            ui::icon_button(ui::Icon::Up, "Previous match", style, Message::SearchGo(-1)),
            ui::icon_button(ui::Icon::Down, "Next match", style, Message::SearchGo(1)),
            ui::icon_button(
                ui::Icon::Close,
                "Close the search",
                style,
                Message::SearchClose
            ),
        ]
        .spacing(6)
        .align_y(iced::alignment::Vertical::Center);
        let card = container(bar).padding([4.0, 10.0]).style(ui::surface(
            style.card,
            style.line,
            ui::PANEL_RADIUS,
        ));
        container(iced::widget::opaque(card))
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .padding(iced::Padding {
                top: titlebar::HEIGHT + 8.0,
                right: 20.0,
                ..iced::Padding::ZERO
            })
            .into()
    }

    /// What to remember for the next start (ADR 0039). Agents are left out:
    /// starting one is for the user to do.
    fn state(&self) -> State {
        fn layout(woop: &Woop, tab: &Tab, node: &pane_grid::Node) -> Layout {
            match node {
                pane_grid::Node::Pane(pane) => Layout::Pane(
                    tab.grid
                        .get(*pane)
                        .and_then(|id| woop.panes.get(id))
                        .and_then(Pane::reported_directory),
                ),
                pane_grid::Node::Split {
                    axis, ratio, a, b, ..
                } => Layout::Split {
                    stacked: *axis == pane_grid::Axis::Horizontal,
                    ratio: *ratio,
                    first: Box::new(layout(woop, tab, a)),
                    second: Box::new(layout(woop, tab, b)),
                },
            }
        }
        let mut state = State {
            window: Some((self.normal_size.width, self.normal_size.height)),
            sidebar: Some((self.sidebar_width, self.sidebar_open)),
            ..State::default()
        };
        state.archived = self.archived.clone();
        state.welcomed = !self.welcome;
        if !self.config.restore {
            return state;
        }
        // Those that are open, and those still to be opened where they were:
        // each with the place it had then. What the user opened stays next
        // to what is before it, or at the end.
        let mut tabs: Vec<(usize, bool, woop_config::state::Tab)> = Vec::new();
        let place_of = |tab: &Tab| self.opened_from.get(&tab.id).copied();
        let opened_last = self.tabs.iter().rposition(|tab| place_of(tab).is_some());
        let mut place = 0;
        for (index, tab) in self.tabs.iter().enumerate() {
            place = match place_of(tab) {
                Some(place) => place,
                None if opened_last.is_none_or(|last| index > last) => usize::MAX,
                None => place,
            };
            let shown = index == self.tabs.active();
            if tab.kind == SessionKind::Terminal {
                let kept = woop_config::state::Tab {
                    name: tab.name.clone(),
                    layout: layout(self, tab, tab.grid.layout()),
                };
                tabs.push((place, shown, kept));
            } else if shown && let Some((_, shown, _)) = tabs.last_mut() {
                // Nothing is remembered of an agent: the one before it is.
                *shown = true;
            }
        }
        for (place, tab) in &self.to_open {
            let at = tabs.partition_point(|&(other, ..)| other < *place);
            tabs.insert(at, (*place, false, tab.clone()));
        }
        state.active = tabs.iter().position(|&(_, shown, _)| shown).unwrap_or(0);
        state.tabs = tabs.into_iter().map(|(.., tab)| tab).collect();
        state
    }

    /// Remembers the sessions and the window.
    fn remember(&mut self) {
        // Nothing was opened yet: what the last run left is still right.
        if self.output.is_none() {
            return;
        }
        self.remembered = self.shape();
        if let Some(path) = state_path() {
            let state = self.state();
            self.keeper.keep(path, state);
        }
    }

    /// What, when it changes, is worth remembering at once; the rest is
    /// when the window closes.
    fn shape(&self) -> (usize, usize, bool) {
        (self.tabs.len(), self.panes.len(), self.sidebar_open)
    }

    /// Opens the sessions of the last run, or one if there were none: the
    /// one that was shown first, and the rest one at a time. What cannot be
    /// opened again is left out.
    fn restore(&mut self) -> Task<Message> {
        let state = std::mem::take(&mut self.restoring);
        let mut wanted = Vec::new();
        for tab in &state.tabs {
            directories(&tab.layout, &mut wanted);
        }
        self.there = still_there(wanted);
        let shown = state.active.min(state.tabs.len().saturating_sub(1));
        self.to_open = state.tabs.into_iter().enumerate().rev().collect();
        if let Some(at) = self.to_open.iter().position(|&(place, _)| place == shown) {
            let first = self.to_open.remove(at);
            self.to_open.push(first);
        }
        self.remembered = self.shape();
        self.restore_next()
    }

    /// Opens the next session of the last run, and then asks for another.
    fn restore_next(&mut self) -> Task<Message> {
        let Some((place, tab)) = self.to_open.pop() else {
            // There is always one.
            return if self.tabs.is_empty() {
                self.new_tab()
            } else {
                Task::none()
            };
        };
        let mut tasks = Vec::new();
        let mut first = None;
        let there = std::mem::take(&mut self.there);
        let layout = self.restore_layout(&tab.layout, &there, &mut tasks, &mut first);
        self.there = there;
        let grid = layout.map(pane_grid::State::with_configuration);
        let opened = grid.zip(first).and_then(|(grid, id)| {
            let focus = grid
                .iter()
                .find(|&(_, &pane)| pane == id)
                .map(|(&at, _)| at);
            let focus = focus?;
            Some((grid, id, focus))
        });
        if let Some((grid, id, focus)) = opened {
            // After those that were before it; the user may have opened or
            // closed others meanwhile.
            let before = |tab: &Tab| self.opened_from.get(&tab.id).is_some_and(|&at| at < place);
            let index = self
                .tabs
                .iter()
                .rposition(before)
                .map_or(0, |last| last + 1);
            self.opened_from.insert(id, place);
            self.tabs.insert(
                index,
                Tab {
                    id,
                    grid,
                    focus,
                    kind: SessionKind::Terminal,
                    name: tab.name,
                },
            );
            if self.tabs.len() == 1 {
                tasks.push(self.focus_current());
            }
        }
        if self.to_open.is_empty() {
            self.opened_from.clear();
            self.there.clear();
            if self.tabs.is_empty() {
                tasks.push(self.new_tab());
            }
            self.remember();
        } else {
            tasks.push(Task::done(Message::RestoreNext));
        }
        Task::batch(tasks)
    }

    fn restore_layout(
        &mut self,
        layout: &Layout,
        there: &HashSet<std::path::PathBuf>,
        tasks: &mut Vec<Task<Message>>,
        opened: &mut Option<PaneId>,
    ) -> Option<pane_grid::Configuration<PaneId>> {
        match layout {
            Layout::Pane(directory) => {
                // A directory that is gone means the default one.
                let directory = directory
                    .clone()
                    .filter(|directory| there.contains(directory));
                let (id, task) = self.spawn_pane_in(directory)?;
                tasks.push(task);
                opened.get_or_insert(id);
                Some(pane_grid::Configuration::Pane(id))
            }
            Layout::Split {
                stacked,
                ratio,
                first,
                second,
            } => {
                let first = self.restore_layout(first, there, tasks, opened);
                let second = self.restore_layout(second, there, tasks, opened);
                match (first, second) {
                    (Some(a), Some(b)) => Some(pane_grid::Configuration::Split {
                        axis: if *stacked {
                            pane_grid::Axis::Horizontal
                        } else {
                            pane_grid::Axis::Vertical
                        },
                        ratio: *ratio,
                        a: Box::new(a),
                        b: Box::new(b),
                    }),
                    (one, other) => one.or(other),
                }
            }
        }
    }

    /// Opens the settings, or closes them.
    fn toggle_settings(&mut self) -> Task<Message> {
        self.command_palette = None;
        self.session_menu = None;
        self.renaming = None;
        self.close_search();
        self.settings = match self.settings {
            Some(_) => None,
            None => Some(settings::Settings::new(&self.config)),
        };
        self.focus_current()
    }

    /// Something happened in the settings.
    fn settings_event(&mut self, event: settings::Event) -> Task<Message> {
        // Its own shortcut closes them, unless one is being recorded.
        let recording = self
            .settings
            .as_ref()
            .is_some_and(settings::Settings::is_recording);
        if !recording
            && let settings::Event::Key(key, modifiers) = &event
            && keys::key_press(key, *modifiers, None, &self.idle_key_context())
                == Some(KeyAction::Command(Command::Settings))
        {
            return self.toggle_settings();
        }
        let Some(settings) = &mut self.settings else {
            return Task::none();
        };
        let escaped = matches!(event, settings::Event::Key(..));
        match settings.update(event, &self.config) {
            settings::Outcome::Stay => Task::none(),
            settings::Outcome::Close => {
                if escaped {
                    self.hold(keyboard::key::Named::Escape);
                }
                self.toggle_settings()
            }
            settings::Outcome::ReadSpecs => self.load_specs(),
            settings::Outcome::CopySpecsPath => match specs_dir() {
                Some(path) => iced::clipboard::write(path.display().to_string()),
                None => Task::none(),
            },
            settings::Outcome::Save(change) => {
                let result = self.save_setting(&change);
                let saved = result.is_ok();
                if let Some(settings) = &mut self.settings {
                    settings.saved(result);
                }
                if !saved {
                    return Task::none();
                }
                self.find_agents()
            }
        }
    }

    /// Writes `change` into the configuration file, and reads it again.
    fn save_setting(&mut self, change: &woop_config::edit::Change) -> Result<(), String> {
        match config_path() {
            Some(path) => {
                woop_config::edit::save(&path, change).map_err(|error| error.to_string())?;
            }
            None => return Err("There is no configuration directory to save it in".to_owned()),
        }
        self.reload_config();
        Ok(())
    }

    /// Closes the welcome of the first start, and remembers that it was
    /// seen.
    fn close_welcome(&mut self) -> Task<Message> {
        if !std::mem::take(&mut self.welcome) {
            return Task::none();
        }
        self.remember();
        self.focus_current()
    }

    /// How far what opened last has come in, from 0 to 1.
    fn entrance(&self) -> f32 {
        match self.opened {
            Some(opened) if self.config.animations => {
                ui::entrance(std::time::Instant::now().saturating_duration_since(opened))
            }
            _ => 1.0,
        }
    }

    /// Whether the palette or a menu is open over the window.
    fn overlay_open(&self) -> bool {
        self.command_palette.is_some()
            || self.block_list.is_some()
            || self.session_menu.is_some()
            || self.asked_paste.is_some()
            || self.welcome
    }

    /// What was chosen in a session's menu.
    fn session_action(&mut self, action: sidebar::SessionAction) -> Task<Message> {
        use sidebar::SessionAction as A;
        let Some(menu) = self.session_menu.take() else {
            return Task::none();
        };
        // The session may have ended, or moved, while its menu was open.
        let Some(index) = self.tabs.index_of(menu.tab) else {
            return self.focus_current();
        };
        self.pending_close = None;
        match action {
            A::Rename => {
                self.rename(index);
                Task::none()
            }
            A::NewHere | A::SplitRight | A::SplitDown => {
                self.tabs.show(index);
                match action {
                    A::NewHere => self.new_tab(),
                    A::SplitRight => self.split(pane_grid::Axis::Vertical),
                    _ => self.split(pane_grid::Axis::Horizontal),
                }
            }
            A::MoveUp | A::MoveDown => {
                let entries = self.sidebar_entries();
                let query = self.session_search.clone().unwrap_or_default();
                let down = action == A::MoveDown;
                let filter = self.sidebar_filter;
                if let Some(other) = sidebar::neighbour(&entries, filter, &query, index, down) {
                    self.tabs.swap(index, other);
                }
                self.focus_current()
            }
            A::Close | A::Archive => {
                let panes: Vec<PaneId> = self.tabs[index].panes().collect();
                let running = panes
                    .iter()
                    .filter_map(|id| self.panes.get(id))
                    .any(|pane| pane.is_running() || pane.activity().is_some());
                if running && menu.confirm != Some(action) {
                    self.session_menu = Some(SessionMenu {
                        confirm: Some(action),
                        ..menu
                    });
                    return Task::none();
                }
                if action == A::Archive {
                    self.archive(index);
                }
                Task::batch(panes.into_iter().map(|id| self.close_pane(id)))
            }
        }
    }

    /// Keeps what session `index` was, to open it again later (ADR 0061):
    /// its name, its directory and its agent, never what it ran or printed.
    fn archive(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let pane = tab.focused().and_then(|id| self.panes.get(&id));
        let (agent, directory) = match &tab.kind {
            SessionKind::Agent { name, path, .. } => (Some(name.clone()), path.clone()),
            SessionKind::Terminal => (None, pane.and_then(Pane::current_directory)),
        };
        let named = tab.name.is_some();
        let name = tab
            .name
            .clone()
            .or_else(|| agent.clone())
            .or_else(|| pane.and_then(Pane::directory_name).map(str::to_owned))
            .unwrap_or_else(|| "Terminal".to_owned());
        let when = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        self.archived.insert(
            0,
            Archived {
                name,
                directory,
                agent,
                when,
                named,
            },
        );
        self.archived.truncate(woop_config::state::MAX_ARCHIVED);
    }

    /// Opens archived session `index` again, in `directory`: its own, found
    /// still there, or none. An agent that is no longer installed is
    /// reported, and the session stays archived.
    fn restore_archived(
        &mut self,
        index: usize,
        directory: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        let Some(session) = self.archived.get(index).cloned() else {
            return Task::none();
        };
        let before = self.tabs.len();
        let task = match &session.agent {
            Some(agent) => {
                let Some(at) = self.agents.iter().position(|known| known.name == *agent) else {
                    // Not known yet: asked again once the agents are found.
                    if !self.agents_found {
                        self.waiting_archived = Some((session, directory));
                        return Task::none();
                    }
                    self.agent_error = Some(format!("{agent} is not installed"));
                    return Task::none();
                };
                self.new_agent_in(at, directory)
            }
            None => match self.spawn_pane_in(directory) {
                Some((id, read)) => {
                    self.tabs.push(Tab::new(id, SessionKind::Terminal));
                    Task::batch([read, self.focus_current()])
                }
                None => Task::none(),
            },
        };
        if self.tabs.len() > before {
            // A name Woop chose is chosen again; one the user gave is kept.
            if session.named
                && let Some(tab) = self.tabs.shown_mut()
            {
                tab.name = Some(session.name);
            }
            self.archived.remove(index);
            self.remember();
        }
        task
    }

    /// Starts renaming the session of tab `index`.
    fn rename(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            self.sidebar_open = true;
            self.command_palette = None;
            self.renaming = Some((tab.id, tab.name.clone().unwrap_or_default()));
        }
    }

    /// A key pressed while a session is renamed.
    fn rename_key(&mut self, key: &keyboard::Key, text: Option<&str>) -> Task<Message> {
        let Some((_, name)) = &mut self.renaming else {
            return Task::none();
        };
        match sidebar::edit_name(name, key, text) {
            sidebar::Edit::Go => Task::none(),
            sidebar::Edit::Cancel => {
                self.hold(keyboard::key::Named::Escape);
                self.renaming = None;
                self.focus_current()
            }
            sidebar::Edit::Done => {
                self.hold(keyboard::key::Named::Enter);
                self.rename_done()
            }
        }
    }

    /// Starts searching the sessions: the sidebar shows, and takes every
    /// key until the search ends.
    fn search_sessions(&mut self) {
        if self.renaming.is_some() || self.asked_paste.is_some() || self.block_list.is_some() {
            return;
        }
        self.sidebar_open = true;
        self.command_palette = None;
        self.session_menu = None;
        self.close_search();
        self.settings = None;
        self.session_search.get_or_insert_with(String::new);
    }

    /// A key pressed while the sessions are searched. Enter shows the first
    /// session listed; Escape ends the search.
    fn session_search_key(&mut self, key: &keyboard::Key, text: Option<&str>) -> Task<Message> {
        let Some(query) = &mut self.session_search else {
            return Task::none();
        };
        match sidebar::edit_name(query, key, text) {
            sidebar::Edit::Go => Task::none(),
            sidebar::Edit::Cancel => {
                self.hold(keyboard::key::Named::Escape);
                self.session_search = None;
                self.focus_current()
            }
            sidebar::Edit::Done => {
                self.hold(keyboard::key::Named::Enter);
                let query = self.session_search.take().unwrap_or_default();
                // Nothing searched: Enter only ends the search.
                if query.trim().is_empty() {
                    return self.focus_current();
                }
                let entries = self.sidebar_entries();
                let (agents, terminals) = sidebar::listed(&entries, self.sidebar_filter, &query);
                match agents.first().or(terminals.first()) {
                    Some(entry) => {
                        let id = entry.id;
                        self.update(Message::SelectTab(id))
                    }
                    None => self.focus_current(),
                }
            }
        }
    }

    /// Keeps the name typed; an empty one gives the session its own back.
    fn rename_done(&mut self) -> Task<Message> {
        if let Some((id, name)) = self.renaming.take()
            && let Some(tab) = self.tabs.get_mut(id)
        {
            let name = name.trim();
            tab.name = (!name.is_empty()).then(|| name.to_owned());
        }
        self.focus_current()
    }

    /// The panes of the shown tab.
    fn shown_panes(&self) -> impl Iterator<Item = PaneId> + '_ {
        self.tabs.shown().into_iter().flat_map(Tab::panes)
    }

    /// Shapes some more of the symbols that wait in the shown panes.
    fn shape_more_glyphs(&mut self) {
        let shown: Vec<_> = self.shown_panes().collect();
        for id in shown {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.shape_more_glyphs();
            }
        }
    }

    /// Whether pane `id` is in the shown tab.
    fn is_shown(&self, id: PaneId) -> bool {
        self.tabs.shows(id)
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        let now = std::time::Instant::now();
        if self.drops_key(&message, now) {
            self.stay_quiet(now);
            return Task::none();
        }
        match message {
            Message::ListenerReady(sender) => {
                if self.output.is_none() {
                    self.output = Some(sender);
                    return Task::batch([self.load_specs(), self.find_agents(), self.restore()]);
                }
            }
            Message::Output(id) => {
                let shown = self.is_shown(id);
                let limit = self
                    .printing
                    .limit(id, self.focused() == Some(id), shown, now);
                let Some(pane) = self.panes.get_mut(&id) else {
                    return Task::none();
                };
                let task = pane
                    .process_output(shown, limit)
                    .map(move |m| Message::Pane(id, m));
                // A pane closes when its shell exits.
                if pane.is_closed() {
                    return Task::batch([task, self.ended(id)]);
                }
                return task;
            }
            Message::Pane(id, pane::Message::Key(KeyAction::Workspace(action))) => {
                // Read by a pane just before the palette opened, or before
                // another one got the focus.
                if !self.takes_keys() && self.focused() == Some(id) {
                    return self.workspace(action);
                }
            }
            // A palette command given a shortcut in the configuration: it
            // acts on the focused pane that read the key.
            Message::Pane(id, pane::Message::Key(KeyAction::Command(command))) => {
                // Like any other key, it withdraws a pending close request.
                self.pending_close = None;
                if !self.takes_keys() && self.focused() == Some(id) {
                    self.palette_target = Some(id);
                    return self.run_command(command);
                }
            }
            Message::Pane(id, message) => {
                if matches!(
                    message,
                    pane::Message::Key(_) | pane::Message::EditorPress(_)
                ) {
                    self.pending_close = None;
                }
                let mut task = Task::none();
                if message.is_click() {
                    task = self.focus_pane(id);
                }
                // Keys handled in one batch with a focus change were read by
                // the pane that had the focus before; they must not reach a
                // shell the user is no longer looking at. While the command
                // palette is open it takes every key.
                if !accepts(self.focused(), self.takes_keys(), id, &message) {
                    return task;
                }
                if let Some(pane) = self.panes.get_mut(&id) {
                    let update = pane
                        .update(message, &mut self.history)
                        .map(move |m| Message::Pane(id, m));
                    if let Some(text) = pane.take_question() {
                        self.opened = Some(now);
                        self.asked_paste = Some(paste::Ask::new(id, text));
                    }
                    task = Task::batch([task, update]);
                }
                return task;
            }
            Message::PaneClicked(handle) => {
                if let Some(id) = self.tab().and_then(|tab| tab.grid.get(handle).copied()) {
                    return self.focus_pane(id);
                }
            }
            Message::PaneResized(event) => {
                if let Some(tab) = self.tabs.shown_mut() {
                    tab.grid.resize(event.split, event.ratio);
                }
            }
            // Sessions may have ended or moved since it was drawn: the one
            // that was clicked, or none.
            Message::SelectTab(id) => {
                // A session found was chosen.
                self.session_search = None;
                if let Some(index) = self.tabs.index_of(id) {
                    self.settings = None;
                    // The close request was for a pane no longer shown.
                    self.pending_close = None;
                    self.tabs.show(index);
                    return self.focus_current();
                }
            }
            Message::ConfigChanged => {
                self.reload_config();
                return Task::batch([self.load_specs(), self.find_agents()]);
            }
            Message::PaletteKey(key, modifiers, text) => {
                // The palette's own shortcut closes it again.
                let toggle = keys::key_press(&key, modifiers, None, &self.idle_key_context())
                    == Some(KeyAction::Workspace(WorkspaceAction::CommandPalette));
                let escaped = key == keyboard::Key::Named(keyboard::key::Named::Escape);
                let Some(palette) = &mut self.command_palette else {
                    return Task::none();
                };
                let outcome = if toggle {
                    Outcome::Close
                } else {
                    palette.key(&key, modifiers, text.as_deref())
                };
                match outcome {
                    Outcome::Stay => {}
                    Outcome::Close => {
                        if escaped {
                            self.hold(keyboard::key::Named::Escape);
                        }
                        return self.close_palette();
                    }
                    Outcome::Run(command) => {
                        self.hold(keyboard::key::Named::Enter);
                        return self.run_command(command);
                    }
                }
            }
            Message::PaletteRun(command) => {
                if self.command_palette.is_some() {
                    return self.run_command(command);
                }
            }
            Message::NotifyReady(sender) => self.notified = Some(sender),
            Message::Notified(tab) => return self.notified(tab),
            Message::PaletteClose => return self.close_palette(),
            Message::BlocksKey(key, modifiers, text) => {
                return self.blocks_key(&key, modifiers, text.as_deref());
            }
            Message::BlocksGo(id) => return self.close_blocks(Some(id)),
            Message::BlocksFailed(only) => {
                if let Some(list) = &mut self.block_list {
                    list.show_failed(only);
                }
            }
            Message::BlocksClose => return self.close_blocks(None),
            Message::RestoreNext => return self.restore_next(),
            Message::PasteKey(key, repeat) => return self.paste_key(&key, repeat),
            Message::PasteConfirm => {
                // A double click may land on the button as it appears.
                if self
                    .asked_paste
                    .as_ref()
                    .is_some_and(|ask| ask.may_accept(now))
                {
                    return self.close_paste(true);
                }
            }
            Message::PasteCancel => return self.close_paste(false),
            Message::NewTabClicked => {
                self.settings = None;
                self.session_search = None;
                return self.new_tab();
            }
            // An older search that finished late is dropped.
            Message::AgentsFound(search, _) if search != self.agent_searches => {}
            Message::AgentsFound(_, found) => {
                self.agents = found;
                self.agents_found = true;
                if let Some((session, directory)) = self.waiting_archived.take() {
                    return self.update(Message::ArchivedChecked(session, directory));
                }
            }
            // A choice from a list that a newer search replaced is dropped:
            // the same place may now hold another agent.
            Message::NewAgent(search, _) if search != self.agent_searches => {}
            Message::NewAgent(_, index) => {
                self.settings = None;
                self.session_search = None;
                return self.new_agent(index);
            }
            Message::ToggleAgentMenu => self.agent_menu_open = !self.agent_menu_open,
            Message::OpenPalette => {
                self.close_search();
                self.settings = None;
                self.session_search = None;
                if !self.takes_keys() {
                    return self.workspace(WorkspaceAction::CommandPalette);
                }
            }
            Message::SidebarClicked => {
                self.sidebar_open = !self.sidebar_open;
                // The search lives in the sidebar: it ends when the sidebar goes.
                self.session_search = None;
                return self.focus_current();
            }
            Message::WindowDrag => {
                return iced::window::latest().and_then(iced::window::drag);
            }
            Message::WindowResize(direction) => {
                return iced::window::latest()
                    .and_then(move |window| iced::window::drag_resize(window, direction));
            }
            Message::WindowMinimize => {
                return iced::window::latest()
                    .and_then(|window| iced::window::minimize(window, true));
            }
            Message::WindowMaximize => {
                return iced::window::latest().and_then(iced::window::toggle_maximize);
            }
            Message::WindowClose => {
                self.remember();
                self.keeper.finish();
                return iced::exit();
            }
            Message::SearchKey(key, modifiers, text) => {
                return self.search_key(&key, modifiers, text.as_deref());
            }
            Message::SearchGo(direction) => self.search_go(direction),
            Message::SearchClose => {
                self.close_search();
                return self.focus_current();
            }
            Message::SettingsClicked => return self.toggle_settings(),
            Message::Settings(event) => return self.settings_event(event),
            Message::KeyPressed(key) => {
                if self.down.contains(&key) {
                    // Down already, and not a repeat: its release was missed.
                    self.held.retain(|&held| held != key);
                } else {
                    self.down.push(key);
                    if self.quiet_unseen || self.quiet_until.is_some_and(|until| now < until) {
                        self.hold(key);
                    }
                }
            }
            Message::SubmitReleased => {
                for pane in self.panes.values_mut() {
                    pane.enter_released();
                }
            }
            Message::KeyReleased(key) => {
                if key == keyboard::key::Named::Enter {
                    for pane in self.panes.values_mut() {
                        pane.enter_released();
                    }
                }
                self.held.retain(|&held| held != key);
                self.down.retain(|&down| down != key);
            }
            Message::SessionMenuEscape => {
                self.hold(keyboard::key::Named::Escape);
                self.session_menu = None;
                return self.focus_current();
            }
            Message::Frame => {
                if std::mem::take(&mut self.quiet_unseen) {
                    self.quiet_until = Some(now + QUIET);
                    self.quiet_last = Some(now + MAX_QUIET);
                }
                if let Some(ask) = &mut self.asked_paste {
                    ask.seen(now);
                }
            }
            Message::WelcomeTheme(name) => {
                // Saved as the settings save it; the window follows the file.
                let change = woop_config::edit::Change::Theme(name.to_owned());
                self.welcome_error = self.save_setting(&change).err();
            }
            Message::WelcomeClose => return self.close_welcome(),
            Message::WelcomeKey(key) => {
                if welcome::closes(&key) {
                    if let keyboard::Key::Named(named) = key {
                        self.hold(named);
                    }
                    return self.close_welcome();
                }
            }
            Message::WindowFocused(focused) => {
                self.window_focused = focused;
                if let Some(ask) = &mut self.asked_paste {
                    ask.look_again();
                }
                // Released elsewhere, nothing says so.
                self.held.clear();
                self.down.clear();
            }
            Message::SessionMenu(id, place) => {
                self.close_search();
                self.settings = None;
                if self.tabs.index_of(id).is_some() && !self.takes_keys() {
                    self.session_menu = Some(SessionMenu {
                        tab: id,
                        place,
                        confirm: None,
                    });
                }
            }
            Message::SessionMenuClose => {
                self.session_menu = None;
                return self.focus_current();
            }
            Message::SessionAction(action) => return self.session_action(action),
            Message::SidebarScrolled(offset) => self.sidebar_scrolled = offset,
            // A minimized window reports no size: the last one is kept.
            Message::WindowSized(size) if size.width < 1.0 || size.height < 1.0 => {}
            Message::WindowSized(size) => {
                self.window_size = size;
                return iced::window::latest()
                    .and_then(iced::window::is_maximized)
                    .map(move |maximized| Message::WindowMaximized(size, maximized));
            }
            Message::WindowMaximized(size, maximized) => {
                self.maximized = maximized;
                if !maximized {
                    self.normal_size = size;
                }
            }
            Message::RenameKey(key, text) => return self.rename_key(&key, text.as_deref()),
            Message::RenameDone => return self.rename_done(),
            Message::SidebarFilter(filter) => self.sidebar_filter = filter,
            Message::SessionSearchOpen => self.search_sessions(),
            Message::SessionSearchKey(key, text) => {
                return self.session_search_key(&key, text.as_deref());
            }
            Message::SessionSearchClose => {
                self.session_search = None;
                return self.focus_current();
            }
            Message::ToggleArchived => self.archived_open = !self.archived_open,
            Message::RestoreArchived(session) => {
                self.session_search = None;
                return match session.directory.clone() {
                    // Whether its folder is still there is asked off the
                    // window's thread: a drive may take a while to answer.
                    Some(directory) => Task::perform(
                        async move {
                            let (sender, receiver) = iced::futures::channel::oneshot::channel();
                            let started = std::thread::Builder::new()
                                .name("woop-archived".to_owned())
                                .spawn(move || {
                                    let there = still_there(vec![directory.clone()])
                                        .contains(&directory)
                                        .then_some(directory);
                                    let _ = sender.send(there);
                                });
                            match started {
                                Ok(_) => receiver.await.unwrap_or_default(),
                                Err(_) => None,
                            }
                        },
                        move |there| Message::ArchivedChecked(session.clone(), there),
                    ),
                    None => self.update(Message::ArchivedChecked(session, None)),
                };
            }
            Message::ArchivedChecked(session, directory) => {
                if let Some(index) = self.archived.iter().position(|kept| *kept == session) {
                    return self.restore_archived(index, directory);
                }
            }
            Message::ForgetArchived(session) => {
                if let Some(index) = self.archived.iter().position(|kept| *kept == session) {
                    self.archived.remove(index);
                    self.remember();
                }
            }
            Message::SidebarGrab => self.sidebar_grabbed = true,
            Message::SidebarDrag(x) => self.sidebar_width = sidebar::width_at(x),
            Message::SidebarDrop => {
                self.sidebar_grabbed = false;
                return self.focus_current();
            }
            Message::GlyphTick => self.shape_more_glyphs(),
            // Drawing the window again is all it takes.
            Message::ActivityTick => {
                for pane in self.panes.values_mut() {
                    pane.tick_activity();
                }
            }
            Message::ShellHistory(shell, commands) => self.history.set_file(shell, commands),
            // An older read that finished late is dropped.
            Message::SpecsLoaded(load, _, _) if load != self.spec_loads => {}
            Message::SpecsLoaded(_, specs, error) => {
                self.spec_error = error;
                for pane in self.panes.values_mut() {
                    pane.set_specs(Arc::clone(&specs));
                }
                self.specs = specs;
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let Some(tab) = self.tab() else {
            return container(text("")).into();
        };
        let palette = &self.palette;
        let grid = PaneGrid::new(&tab.grid, |handle, &id, _maximized| {
            let focused = handle == tab.focus;
            let content = match self.panes.get(&id) {
                Some(pane) => pane
                    .view(palette, focused && !self.takes_keys(), self.window_focused)
                    .map(move |m| Message::Pane(id, m)),
                None => text("").into(),
            };
            // The gap between panes shows as a line; the editor's edge says
            // which one takes the keys.
            pane_grid::Content::new(content).style(ui::fill(palette.background))
        })
        .on_click(Message::PaneClicked)
        .on_resize(8, Message::PaneResized)
        .spacing(1)
        .width(Length::Fill)
        .height(Length::Fill);

        // Always there, so that a notice that comes or goes does not rebuild
        // what is under it.
        let mut banners = column![];
        let notices = [
            self.pending_close.map(|_| {
                close_prompt(palette::shortcut(
                    Command::ClosePane,
                    keys::Shortcuts::platform(),
                    &self.bindings,
                ))
            }),
            self.config_error.as_ref().map(|error| {
                format!("Configuration not applied, the previous settings stay: {error}")
            }),
            self.keys_error
                .as_ref()
                .map(|error| format!("A shortcut does not work: {error}")),
            self.shell_error.as_ref().map(|error| {
                if self.config.shell.is_some() {
                    format!(
                        "The configured shell could not start, the default shell is used: {error}"
                    )
                } else {
                    format!("The system's own shell is used: {error}")
                }
            }),
            self.spec_error
                .as_ref()
                .map(|error| format!("Some command specifications were not used: {error}")),
            self.agent_error.clone(),
            self.renaming
                .as_ref()
                .filter(|(id, _)| self.tabs.index_of(*id).is_none())
                .map(|_| "The session that was being renamed ended: press Escape".to_owned()),
            self.focused()
                .and_then(|id| self.panes.get(&id)?.hidden_notice())
                .map(str::to_owned),
        ];
        let style = ui::Style::from(palette);
        for notice in notices.into_iter().flatten() {
            // One line; a long message is cut at the panel's edge.
            let message = ui::label(
                glyphs::drawable_line(&notice, ui::font()),
                ui::TEXT,
                style.warning,
            );
            let banner = container(message)
                .width(Length::Fill)
                .padding([8.0, 12.0])
                .clip(true)
                .style(ui::surface(
                    theme::tint(style.warning, style.panel),
                    style.line,
                    ui::RADIUS,
                ));
            banners = banners.push(container(banner).padding(4));
        }
        // Keyed by the tab, so switching tabs gives each its own widget
        // state (grid sizes, editor focus) instead of reusing another's.
        let grid = match &self.settings {
            Some(settings) => {
                settings::view(settings, &self.config, &self.bindings, &self.specs, style)
            }
            None => keyed_column([(
                tab.id,
                Element::from(container(grid).style(ui::fill(style.line))),
            )])
            .height(Length::Fill)
            .into(),
        };
        // The terminal is a panel set into the window (ADR 0035). Its edge
        // keeps the grid off the rounded corners.
        let panel = container(column![banners, grid])
            .padding(4)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(ui::surface(style.panel, style.line, ui::PANEL_RADIUS));
        let panel = container(panel).padding(iced::Padding {
            top: 0.0,
            right: 8.0,
            bottom: 8.0,
            left: if self.sidebar_open { 0.0 } else { 8.0 },
        });
        // The sessions sidebar sits on the left, unless hidden (ADR 0030).
        let body: Element<'_, Message> = if self.sidebar_open {
            row![
                sidebar::view(
                    &self.sidebar_entries(),
                    sidebar::View {
                        agents: &self.agents,
                        search: self.agent_searches,
                        menu_open: self.agent_menu_open,
                        width: self.sidebar_width,
                        filter: self.sidebar_filter,
                        query: self.session_search.as_deref(),
                        archived: &self.archived,
                        archived_open: self.archived_open,
                    },
                    style,
                ),
                panel
            ]
            .into()
        } else {
            panel.into()
        };
        let shortcut = palette::shortcut(
            Command::CommandPalette,
            keys::Shortcuts::platform(),
            &self.bindings,
        );
        let window =
            container(column![titlebar::view(style, shortcut), body]).style(ui::fill(style.chrome));
        // The same structure whether the palette is open or not, so opening
        // it does not rebuild the panes' widget state.
        let mut layers = stack![window];
        if let Some(search) = &self.search {
            layers = layers.push(self.search_bar(search, style));
        }
        // While the sidebar's edge is held, the mouse belongs to it; while a
        // session is renamed, a click keeps the name.
        let blank = || {
            iced::widget::Space::new()
                .width(Length::Fill)
                .height(Length::Fill)
        };
        if self.sidebar_grabbed {
            layers = layers.push(
                mouse_area(blank())
                    .interaction(iced::mouse::Interaction::ResizingHorizontally)
                    .on_move(|point| Message::SidebarDrag(point.x))
                    .on_release(Message::SidebarDrop)
                    .on_exit(Message::SidebarDrop),
            );
        } else if self.renaming.is_some() {
            layers = layers.push(mouse_area(blank()).on_press(Message::RenameDone));
        } else if self.session_search.is_some() {
            // The sidebar stays usable: its filters and the sessions found.
            layers = layers.push(row![
                iced::widget::Space::new().width(self.sidebar_width),
                mouse_area(blank()).on_press(Message::SessionSearchClose)
            ]);
        }
        if let Some(menu) = &self.session_menu {
            let place = sidebar::menu_place(menu.place, self.sidebar_scrolled, self.window_size);
            let card = iced::widget::opaque(sidebar::menu(style, menu.confirm));
            layers = layers
                .push(iced::widget::opaque(
                    mouse_area(blank()).on_press(Message::SessionMenuClose),
                ))
                .push(iced::widget::pin(card).position(place));
        }
        if let Some(written) = self.written() {
            layers = layers.push(ime::take(self.writing_place(), written));
        }
        // A maximized window has no edges to drag.
        if titlebar::OWN_FRAME && !self.maximized {
            layers = layers.push(titlebar::edges());
        }
        if let Some(command_palette) = &self.command_palette {
            layers = layers.push(self.palette_view(command_palette));
        }
        if let Some(list) = &self.block_list {
            let panel = list.view(ui::Style::from(&self.palette));
            layers = layers.push(self.over_window(panel, Message::BlocksClose));
        }
        if let Some(ask) = &self.asked_paste {
            let there = self.panes.contains_key(&ask.pane);
            let height = self.window_size.height;
            let style = ui::Style::from(&self.palette);
            let panel = ask.view(self.metrics.font, there, height, style);
            layers = layers.push(self.over_window(panel, Message::PasteCancel));
        }
        if self.welcome {
            let style = ui::Style::from(&self.palette);
            let shortcut = palette::shortcut(
                Command::CommandPalette,
                keys::Shortcuts::platform(),
                &self.bindings,
            );
            let card = welcome::view(
                style,
                &self.config.theme,
                shortcut,
                self.welcome_error.as_deref(),
                Message::WelcomeTheme,
                Message::WelcomeClose,
            );
            layers = layers.push(self.over_window(card, Message::WelcomeClose));
        }
        layers.into()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            Subscription::run(output_listener),
            Subscription::run(notify_listener),
            // Always: a release may come with the press that closes a panel.
            iced::event::listen_with(key_changed),
            Subscription::run(config_listener),
            iced::window::events().filter_map(window_focus),
        ];
        // Not while the palette is open over it.
        if self.search.is_some() && !self.overlay_open() {
            subscriptions.push(keyboard::listen().filter_map(search_key_press));
        }
        if self.settings.is_some() {
            subscriptions.push(keyboard::listen().filter_map(settings_key_press));
        }
        let unseen = self.asked_paste.as_ref().is_some_and(paste::Ask::is_unseen);
        if unseen || self.quiet_unseen || self.overlay_open() && self.entrance() < 1.0 {
            subscriptions.push(iced::window::frames().map(|_| Message::Frame));
        }
        if self.session_menu.is_some() {
            subscriptions.push(keyboard::listen().filter_map(menu_key_press));
        }
        if self.renaming.is_some() {
            subscriptions.push(keyboard::listen().filter_map(rename_key_press));
        }
        if self.session_search.is_some() {
            subscriptions.push(keyboard::listen().filter_map(session_search_key_press));
        }
        // Keys reach the command palette only while it is open; the panes
        // take none meanwhile, so none is captured before it.
        if self.command_palette.is_some() {
            subscriptions.push(keyboard::listen().filter_map(palette_key));
        }
        if self.block_list.is_some() {
            subscriptions.push(keyboard::listen().filter_map(blocks_key_press));
        }
        if self.asked_paste.is_some() {
            subscriptions.push(keyboard::listen().filter_map(paste_key_press));
        }
        if self.welcome {
            subscriptions.push(keyboard::listen().filter_map(welcome_key_press));
        }
        // Only while the shown panes have symbols to shape.
        if self
            .shown_panes()
            .any(|id| self.panes.get(&id).is_some_and(Pane::glyphs_pending))
        {
            subscriptions.push(Subscription::run(glyph_ticker));
        }
        // Only while a card shown may change: nothing runs once all agents
        // are quiet.
        let now = std::time::Instant::now();
        if (self.sidebar_open || !self.window_focused)
            && self
                .panes
                .values()
                .filter_map(Pane::activity)
                .any(|activity| activity.changes(now))
        {
            subscriptions.push(Subscription::run(activity_ticker));
        }
        Subscription::batch(subscriptions)
    }

    /// Key meanings with nothing selected and no editor, for shortcuts that
    /// do not depend on a pane.
    fn idle_key_context(&self) -> keys::KeyContext {
        keys::KeyContext {
            mode: woop_term::TerminalMode::default(),
            has_selection: false,
            shortcuts: keys::Shortcuts::platform(),
            editor_active: false,
            bindings: Arc::clone(&self.bindings),
        }
    }

    /// Key meanings with something selected, for copying.
    fn copy_context(&self) -> keys::KeyContext {
        keys::KeyContext {
            has_selection: true,
            ..self.idle_key_context()
        }
    }

    fn close_palette(&mut self) -> Task<Message> {
        self.command_palette = None;
        self.palette_target = None;
        self.focus_current()
    }

    /// Runs a command chosen in the command palette, which closes.
    fn run_command(&mut self, command: Command) -> Task<Message> {
        let target = self.palette_target;
        let task = self.close_palette();
        // A command that acts on a pane runs only on the one the palette
        // was opened for: if it closed in the meantime, another pane now has
        // the focus and the user did not choose it.
        let on_target = self
            .focused()
            .is_some_and(|focused| still_target(target, focused));
        if acts_on_pane(command) && !on_target {
            return task;
        }
        // Kept while the command runs, for the pane commands.
        self.palette_target = target;
        let run = match command {
            Command::CommandPalette => self.workspace(WorkspaceAction::CommandPalette),
            Command::NewTab => self.workspace(WorkspaceAction::NewTab),
            Command::ClosePane => self.workspace(WorkspaceAction::ClosePane),
            Command::NextTab => self.workspace(WorkspaceAction::NextTab),
            Command::PreviousTab => self.workspace(WorkspaceAction::PreviousTab),
            Command::SplitRight => self.workspace(WorkspaceAction::SplitRight),
            Command::SplitDown => self.workspace(WorkspaceAction::SplitDown),
            Command::FocusLeft => self.workspace(WorkspaceAction::Focus(Direction::Left)),
            Command::FocusRight => self.workspace(WorkspaceAction::Focus(Direction::Right)),
            Command::FocusUp => self.workspace(WorkspaceAction::Focus(Direction::Up)),
            Command::FocusDown => self.workspace(WorkspaceAction::Focus(Direction::Down)),
            Command::CopyLastCommandLine => {
                self.send_to_focused(pane::Message::Command(PaneCommand::CopyLastCommand))
            }
            Command::CopyLastOutput => {
                self.send_to_focused(pane::Message::Command(PaneCommand::CopyLastOutput))
            }
            Command::ToggleLastOutput => {
                self.send_to_focused(pane::Message::Command(PaneCommand::ToggleLastOutput))
            }
            Command::ScrollToBottom => {
                self.send_to_focused(pane::Message::Command(PaneCommand::ScrollToBottom))
            }
            Command::PreviousBlock => {
                self.send_to_focused(pane::Message::Key(KeyAction::JumpBlock(-1)))
            }
            Command::NextBlock => self.send_to_focused(pane::Message::Key(KeyAction::JumpBlock(1))),
            Command::CopySelection => self.send_to_focused(pane::Message::Key(KeyAction::Copy)),
            Command::Paste => self.send_to_focused(pane::Message::Key(KeyAction::Paste)),
            Command::CopyConfigPath => match config_path() {
                Some(path) => iced::clipboard::write(path.display().to_string()),
                None => Task::none(),
            },
            Command::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                self.session_search = None;
                Task::none()
            }
            Command::NextAttention => self.next_attention(),
            Command::Settings => self.toggle_settings(),
            Command::Search => self.open_search(),
            Command::Commands => self.open_blocks(),
            Command::PreviousFailed | Command::NextFailed => {
                let direction = if command == Command::NextFailed {
                    1
                } else {
                    -1
                };
                if let Some(pane) = self.focused().and_then(|id| self.panes.get_mut(&id)) {
                    pane.jump_to_failed(direction);
                }
                Task::none()
            }
            Command::SearchSessions => {
                self.search_sessions();
                Task::none()
            }
            Command::RenameSession => {
                self.rename(self.tabs.active());
                Task::none()
            }
            Command::ReloadConfig => {
                self.reload_config();
                Task::batch([self.load_specs(), self.find_agents()])
            }
        };
        self.palette_target = None;
        Task::batch([task, run])
    }

    /// Sends a message to the focused pane.
    fn send_to_focused(&mut self, message: pane::Message) -> Task<Message> {
        // Only to the pane the palette was opened for: if it closed in the
        // meantime, another pane now has the focus and the user did not
        // choose it.
        match self.focused() {
            Some(id) if still_target(self.palette_target, id) => {
                self.update(Message::Pane(id, message))
            }
            _ => Task::none(),
        }
    }

    /// The command palette, drawn over the panes. A click outside it closes
    /// it.
    fn palette_view<'a>(&'a self, command_palette: &'a CommandPalette) -> Element<'a, Message> {
        /// Commands shown at once; the list follows the chosen one.
        const VISIBLE: usize = 12;
        let style = ui::Style::from(&self.palette);
        let shortcuts = keys::Shortcuts::platform();
        let matches = command_palette.matches();
        let selected = command_palette.selected();
        let first = selected.saturating_sub(VISIBLE - 1);

        let query = if command_palette.query().is_empty() {
            ui::label("Search commands", 15.0, style.muted)
        } else {
            let query = format!("{}\u{2502}", command_palette.query());
            ui::label(query, 15.0, style.text)
        };
        let search = row![ui::Icon::Search.view(16.0, style.muted), query]
            .spacing(10)
            .align_y(iced::alignment::Vertical::Center);
        let search = container(search).width(Length::Fill).padding([13.0, 16.0]);
        let divider = container(iced::widget::Space::new())
            .width(Length::Fill)
            .height(1)
            .style(ui::fill(style.line));
        // A shortcut as keycaps, one per key: `Ctrl` `Shift` `P`.
        let keycaps = |shortcut: String| {
            row(shortcut_keys(&shortcut).into_iter().map(|key| {
                container(ui::label(key, ui::SMALL, style.muted))
                    .padding([1.0, 6.0])
                    .style(ui::surface(style.card, style.line, 4.0))
                    .into()
            }))
            .spacing(3)
        };
        let items =
            matches
                .iter()
                .enumerate()
                .skip(first)
                .take(VISIBLE)
                .map(|(index, &command)| {
                    let shortcut =
                        palette::shortcut(command, shortcuts, &self.bindings).unwrap_or_default();
                    let name = ui::label(palette::label(command), ui::TEXT, style.text);
                    let line = row![container(name).width(Length::Fill), keycaps(shortcut)]
                        .spacing(16)
                        .align_y(iced::alignment::Vertical::Center);
                    button(line)
                        .on_press(Message::PaletteRun(command))
                        .width(Length::Fill)
                        .padding([6.0, 10.0])
                        .style(ui::row_style(style, index == selected))
                        .into()
                });
        let mut list = column![].spacing(1);
        if matches.is_empty() {
            let none = ui::label("No command matches", ui::TEXT, style.muted);
            list = list.push(container(none).padding([6.0, 10.0]));
        }
        let list = container(list.extend(items)).padding(6);

        let panel = container(column![search, divider, list])
            .width(Length::Fixed(560.0))
            .clip(true)
            .style(ui::surface(style.card, style.line, ui::PANEL_RADIUS));
        self.over_window(panel, Message::PaletteClose)
    }

    /// Opens the list of the focused pane's commands (ADR 0042).
    fn open_blocks(&mut self) -> Task<Message> {
        let Some((id, pane)) = self
            .focused()
            .and_then(|id| Some((id, self.panes.get(&id)?)))
        else {
            return Task::none();
        };
        self.block_list = Some(pane.block_list(id));
        self.opened = Some(std::time::Instant::now());
        self.command_palette = None;
        self.session_menu = None;
        self.renaming = None;
        self.settings = None;
        self.close_search();
        Task::none()
    }

    /// Closes the question about a paste; if `accepted`, what was asked
    /// about is pasted, only into the pane it was for.
    fn close_paste(&mut self, accepted: bool) -> Task<Message> {
        let Some(ask) = self.asked_paste.take() else {
            return Task::none();
        };
        let mut task = Task::none();
        if accepted
            && self.focused() == Some(ask.pane)
            && let Some(pane) = self.panes.get_mut(&ask.pane)
        {
            let id = ask.pane;
            task = pane
                .paste_confirmed(ask.text, &mut self.history)
                .map(move |m| Message::Pane(id, m));
        }
        Task::batch([task, self.focus_current()])
    }

    /// A key pressed while the question about a paste is open.
    fn paste_key(&mut self, key: &keyboard::Key, repeat: bool) -> Task<Message> {
        let now = std::time::Instant::now();
        let outcome = match &self.asked_paste {
            Some(ask) => ask.key(key, repeat, now),
            None => return Task::none(),
        };
        match outcome {
            paste::Outcome::Stay => Task::none(),
            paste::Outcome::Cancel => {
                self.hold(keyboard::key::Named::Escape);
                self.close_paste(false)
            }
            paste::Outcome::Paste => {
                self.hold(keyboard::key::Named::Enter);
                self.close_paste(true)
            }
        }
    }

    /// Closes the list of commands, going to block `go` if there is one.
    fn close_blocks(&mut self, go: Option<u64>) -> Task<Message> {
        if let Some(list) = self.block_list.take()
            && let Some(block) = go
            && let Some(pane) = self.panes.get_mut(&list.pane)
        {
            pane.go_to_block(block);
        }
        self.focus_current()
    }

    /// A key pressed while the list of commands is open.
    fn blocks_key(
        &mut self,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
        text: Option<&str>,
    ) -> Task<Message> {
        // Its own shortcut closes it again.
        let toggle = keys::key_press(key, modifiers, None, &self.idle_key_context())
            == Some(KeyAction::Command(Command::Commands));
        let Some(list) = &mut self.block_list else {
            return Task::none();
        };
        if toggle {
            return self.close_blocks(None);
        }
        match list.key(key, modifiers, text) {
            blocklist::Outcome::Stay => Task::none(),
            blocklist::Outcome::Close => {
                self.hold(keyboard::key::Named::Escape);
                self.close_blocks(None)
            }
            blocklist::Outcome::Go(id) => {
                self.hold(keyboard::key::Named::Enter);
                self.close_blocks(Some(id))
            }
        }
    }

    /// A panel over the panes, which it dims. A click outside sends `close`.
    fn over_window<'a>(
        &self,
        panel: impl Into<Element<'a, Message>>,
        close: Message,
    ) -> Element<'a, Message> {
        let entrance = self.entrance();
        let overlay = container(iced::widget::opaque(panel))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .padding(iced::Padding {
                top: 48.0 - 10.0 * (1.0 - entrance),
                left: 16.0,
                right: 16.0,
                ..iced::Padding::ZERO
            })
            // The window behind it is dimmed, so the panel stands out.
            .style(move |_theme| container::Style {
                background: Some(Background::Color(iced::Color {
                    a: 0.45 * entrance,
                    ..iced::Color::BLACK
                })),
                ..container::Style::default()
            });
        iced::widget::opaque(mouse_area(overlay).on_press(close))
    }

    /// The sessions shown in the sidebar: each tab, named and described by
    /// its focused pane.
    fn sidebar_entries(&self) -> Vec<sidebar::Entry> {
        let now = std::time::Instant::now();
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let pane = tab.focused().and_then(|id| self.panes.get(&id));
                // Programs choose these texts (ADR 0034).
                let font = ui::font();
                // The agent runs in the tab's first pane. Once it exits, what
                // is left of the tab (a split) is a terminal.
                let activity = self.panes.get(&tab.id).and_then(Pane::activity);
                let place = pane.and_then(Pane::directory_name);
                let (name, project, agent) = match (&tab.kind, activity) {
                    (
                        SessionKind::Agent {
                            name,
                            started,
                            directory,
                            ..
                        },
                        Some(activity),
                    ) => (
                        name.clone(),
                        directory.as_deref(),
                        Some(sidebar::AgentCard {
                            minutes: started.elapsed().as_secs() / 60,
                            state: activity.state(now),
                            attention: activity.needs_attention(now),
                            notice: activity
                                .last_notice()
                                .map(|notice| glyphs::drawable_text(notice, font)),
                        }),
                    ),
                    // Its project already says where it is.
                    _ if place.is_some() => ("Terminal".to_owned(), place, None),
                    _ => (
                        glyphs::drawable_name(
                            &sidebar::session_name(pane.and_then(Pane::title)),
                            font,
                        ),
                        None,
                        None,
                    ),
                };
                // A name the user gave it, or is giving it, comes first.
                let renaming = match &self.renaming {
                    Some((id, text)) if *id == tab.id => Some(text),
                    _ => None,
                };
                let name = match (renaming, &tab.name) {
                    (Some(text), _) => {
                        format!("{}\u{2502}", glyphs::drawable_name(text, font))
                    }
                    (None, Some(name)) => glyphs::drawable_name(name, font),
                    (None, None) => name,
                };
                sidebar::Entry {
                    id: tab.id,
                    index,
                    name,
                    command: pane
                        .and_then(Pane::last_command)
                        .map(|command| glyphs::drawable_text(command, font)),
                    project: project.map(|project| glyphs::drawable_name(project, font)),
                    status: pane.map_or(sidebar::Status::Idle, Pane::status),
                    active: index == self.tabs.active(),
                    agent,
                }
            })
            .collect()
    }

    fn tab(&self) -> Option<&Tab> {
        self.tabs.shown()
    }

    /// The pane with the keyboard focus.
    fn focused(&self) -> Option<PaneId> {
        self.tabs.focused()
    }

    /// Gives the keyboard to the focused pane's editor, if it is active.
    fn focus_current(&self) -> Task<Message> {
        match self.focused() {
            Some(id) => self.panes[&id].focus().map(move |m| Message::Pane(id, m)),
            None => Task::none(),
        }
    }

    /// Moves the focus to pane `id` of the shown tab.
    fn focus_pane(&mut self, id: PaneId) -> Task<Message> {
        self.tabs.focus(id);
        self.focus_current()
    }

    fn workspace(&mut self, action: WorkspaceAction) -> Task<Message> {
        if withdraws_close(action) {
            self.pending_close = None;
        }
        match action {
            WorkspaceAction::NewTab => self.new_tab(),
            WorkspaceAction::CommandPalette => {
                self.opened = Some(std::time::Instant::now());
                self.command_palette = Some(CommandPalette::default());
                self.palette_target = self.focused();
                Task::none()
            }
            WorkspaceAction::ClosePane => {
                let Some(id) = self.focused() else {
                    return Task::none();
                };
                // A running command is only ended after a second request.
                if self.panes[&id].is_running() && self.pending_close != Some(id) {
                    self.pending_close = Some(id);
                    return Task::none();
                }
                self.close_pane(id)
            }
            WorkspaceAction::NextTab | WorkspaceAction::PreviousTab => {
                self.tabs.step(action == WorkspaceAction::NextTab);
                self.focus_current()
            }
            WorkspaceAction::SplitRight => self.split(pane_grid::Axis::Vertical),
            WorkspaceAction::SplitDown => self.split(pane_grid::Axis::Horizontal),
            WorkspaceAction::Focus(direction) => {
                let direction = match direction {
                    Direction::Left => pane_grid::Direction::Left,
                    Direction::Right => pane_grid::Direction::Right,
                    Direction::Up => pane_grid::Direction::Up,
                    Direction::Down => pane_grid::Direction::Down,
                };
                self.tabs.move_focus(direction);
                self.focus_current()
            }
        }
    }

    /// Starts a shell in a new pane, at the size of the focused pane, and
    /// reads its shell's history file if no pane has yet (ADR 0023).
    fn spawn_pane(&mut self) -> Option<(PaneId, Task<Message>)> {
        // Where the focused pane's shell is, as it reported in a signed mark
        // (ADR 0022); otherwise the default directory.
        let focused = self.focused().and_then(|focused| self.panes.get(&focused));
        let directory = focused.and_then(Pane::current_directory);
        self.spawn_pane_in(directory)
    }

    /// Starts a shell in a new pane, in `directory` or else the default one.
    fn spawn_pane_in(
        &mut self,
        directory: Option<std::path::PathBuf>,
    ) -> Option<(PaneId, Task<Message>)> {
        let output = self.output.clone()?;
        let id = self.next_id;
        self.next_id += 1;
        let focused = self.focused().and_then(|focused| self.panes.get(&focused));
        let size = focused.map_or(INITIAL_SIZE, Pane::size);
        let notify = move || {
            let _ = output.unbounded_send(id);
        };
        let configured = self.config.shell.as_ref().map(|shell| {
            shell
                .args
                .iter()
                .fold(ShellCommand::new(&shell.program), |command, arg| {
                    command.arg(arg)
                })
        });
        let mut shell = None;
        // Used by both, one after the other.
        let programs = std::cell::RefCell::new(std::mem::take(&mut self.programs));
        let mut missing = None;
        let default = || {
            let (shell, why) = programs.borrow_mut().default_shell();
            missing = why;
            shell
        };
        let mut tried = Vec::new();
        let (started, shell_error) = start_shell(configured, default, |command| {
            let command = programs.borrow_mut().resolve(command)?;
            tried.push(command.program.clone());
            // The last command tried is the one that runs.
            shell = shell_integration::Shell::detect(&command.program);
            let command = match &directory {
                Some(directory) => command.cwd(directory),
                None => command,
            };
            shell_integration::spawn(command, size, notify.clone())
                .map_err(|error| error.to_string())
        });
        self.programs = programs.into_inner();
        // Looked for again the next time, in case they moved.
        let failed = if started.is_ok() {
            tried.len() - 1
        } else {
            tried.len()
        };
        for program in &tried[..failed] {
            self.programs.forget_one(program);
        }
        // The one that is missing matters only if it is the one to use.
        self.shell_error = match shell_error {
            Some(error) => Some(error),
            None if self.config.shell.is_none() => missing,
            None => None,
        };
        match started {
            Ok(session) => {
                self.panes.insert(
                    id,
                    Pane::new(
                        id,
                        session,
                        size,
                        self.metrics,
                        Arc::clone(&self.bindings),
                        shell,
                        Arc::clone(&self.specs),
                    ),
                );
                if let (Some(pane), Some(program)) = (self.panes.get_mut(&id), tried.last()) {
                    pane.runs(&program.to_string_lossy());
                    if shell.is_some() && shell_integration::shared_directory().is_some() {
                        pane.tell("Others could change Woop's files: the shell runs without blocks (see the configuration guide)");
                    }
                }
                Some((id, self.read_history(shell)))
            }
            Err(error) => {
                eprintln!("woop: failed to start the shell: {error}");
                None
            }
        }
    }

    /// Reads the user's command specifications on a thread of its own and
    /// puts them before the bundled ones (ADR 0024).
    fn load_specs(&mut self) -> Task<Message> {
        self.spec_loads += 1;
        let load = self.spec_loads;
        Task::perform(
            async {
                let (sender, receiver) = iced::futures::channel::oneshot::channel();
                let started = std::thread::Builder::new()
                    .name("woop-specs".to_owned())
                    .spawn(move || {
                        let (user, errors) = specs_dir()
                            .map(|dir| woop_config::spec::load_dir(&dir))
                            .unwrap_or_default();
                        let error = errors.first().map(|first| match errors.len() {
                            1 => first.to_string(),
                            more => format!("{first} (and {} more)", more - 1),
                        });
                        let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
                        let _ = sender.send((specs::Specs::with_errors(user, &lines), error));
                    });
                match started {
                    Ok(_) => receiver
                        .await
                        .unwrap_or_else(|_| (specs::Specs::new(Vec::new()), None)),
                    Err(error) => (specs::Specs::new(Vec::new()), Some(error.to_string())),
                }
            },
            move |(specs, error)| Message::SpecsLoaded(load, specs, error),
        )
    }

    /// Reads `shell`'s history file on a thread of its own, once per window.
    fn read_history(&mut self, shell: Option<shell_integration::Shell>) -> Task<Message> {
        let Some(shell) = shell.filter(|shell| !self.histories_read.contains(shell)) else {
            return Task::none();
        };
        self.histories_read.push(shell);
        Task::perform(
            async move {
                let (sender, receiver) = iced::futures::channel::oneshot::channel();
                let started = std::thread::Builder::new()
                    .name("woop-history".to_owned())
                    .spawn(move || {
                        let _ = sender.send(shell_history::load(shell));
                    });
                match started {
                    Ok(_) => receiver.await.unwrap_or_default(),
                    Err(_) => Vec::new(),
                }
            },
            move |commands| Message::ShellHistory(shell, commands.into()),
        )
    }

    /// Opens a session running agent `index` of the installed ones (ADR
    /// 0031), in the focused pane's directory. An agent that cannot start
    /// is reported; no shell is started in its place.
    fn new_agent(&mut self, index: usize) -> Task<Message> {
        let directory = self
            .focused()
            .and_then(|focused| self.panes.get(&focused))
            .and_then(Pane::current_directory);
        self.new_agent_in(index, directory)
    }

    /// Opens a session running agent `index` of the installed ones in
    /// `directory`, or Woop's own if there is none.
    fn new_agent_in(
        &mut self,
        index: usize,
        directory: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        self.agent_menu_open = false;
        let Some(agent) = self.agents.get(index).cloned() else {
            return Task::none();
        };
        let Some(output) = self.output.clone() else {
            return Task::none();
        };
        let id = self.next_id;
        self.next_id += 1;
        let focused = self.focused().and_then(|focused| self.panes.get(&focused));
        let size = focused.map_or(INITIAL_SIZE, Pane::size);
        let notify = move || {
            let _ = output.unbounded_send(id);
        };
        let command = agent
            .args
            .iter()
            .fold(ShellCommand::new(&agent.program), |command, arg| {
                command.arg(arg)
            });
        let command = match &directory {
            Some(directory) => command.cwd(directory),
            None => command,
        };
        // Not a shell: started without the integration, and its session
        // ignores marks without the token, so its output cannot make blocks.
        let session = match shell_integration::spawn_agent(command, size, notify) {
            Ok(session) => session,
            Err(error) => {
                self.agent_error = Some(format!("{} could not start: {error}", agent.name));
                // It may have moved.
                return self.find_agents();
            }
        };
        self.agent_error = None;
        let mut pane = Pane::new(
            id,
            session,
            size,
            self.metrics,
            Arc::clone(&self.bindings),
            None,
            Arc::clone(&self.specs),
        );
        pane.follow_activity();
        self.panes.insert(id, pane);
        let kind = SessionKind::Agent {
            name: agent.name,
            started: std::time::Instant::now(),
            directory: directory
                .as_deref()
                .and_then(|directory| directory.file_name())
                .map(|name| name.to_string_lossy().into_owned()),
            path: directory,
        };
        self.tabs.push(Tab::new(id, kind));
        self.focus_current()
    }

    /// Finds which configured agents are installed, on a thread of its own:
    /// looking programs up in `PATH` touches the file system (ADR 0031).
    fn find_agents(&mut self) -> Task<Message> {
        self.agent_searches += 1;
        let search = self.agent_searches;
        let configured = self.config.agents.clone();
        let kept = self.agents.clone();
        Task::perform(
            async move {
                let (sender, receiver) = iced::futures::channel::oneshot::channel();
                let before = kept.clone();
                let started = bounded::start(&bounded::AGENTS, 4, move || {
                    let found = programs::installed(configured, woop_term::find_program);
                    let _ = sender.send(found);
                });
                // Too many wait for a drive that does not answer: those known
                // stay.
                if started {
                    receiver.await.unwrap_or(before)
                } else {
                    before
                }
            },
            move |found| Message::AgentsFound(search, found),
        )
    }

    fn new_tab(&mut self) -> Task<Message> {
        let Some((id, read)) = self.spawn_pane() else {
            // Without any pane there is nothing to show.
            return if self.tabs.is_empty() {
                iced::exit()
            } else {
                Task::none()
            };
        };
        self.tabs.push(Tab::new(id, SessionKind::Terminal));
        Task::batch([read, self.focus_current()])
    }

    fn split(&mut self, axis: pane_grid::Axis) -> Task<Message> {
        let Some((id, read)) = self.spawn_pane() else {
            return Task::none();
        };
        self.tabs.split(axis, id);
        Task::batch([read, self.focus_current()])
    }

    /// Pane `id` ended by itself. If it was typed into, what is being typed
    /// is not for the one that is shown in its place.
    fn ended(&mut self, id: PaneId) -> Task<Message> {
        let typed_into = self.focused() == Some(id);
        let task = self.close_pane(id);
        if typed_into {
            let now = std::time::Instant::now();
            self.quiet_unseen = true;
            self.quiet_until = Some(now + QUIET);
            self.quiet_last = Some(now + MAX_QUIET);
            for key in self.down.clone() {
                self.hold(key);
            }
        }
        task
    }

    /// There are no sessions, nor any still to be opened.
    fn is_over(&self) -> bool {
        self.tabs.is_empty() && self.to_open.is_empty()
    }

    /// Closes pane `id`, ending its session. Its tab closes with its last
    /// pane, and the window with its last tab.
    fn close_pane(&mut self, id: PaneId) -> Task<Message> {
        self.pending_close = None;
        self.panes.remove(&id);
        match self.tabs.remove(id) {
            Removed::Nothing => return Task::none(),
            Removed::Pane => {}
            Removed::Tab if self.is_over() => {
                self.remember();
                self.keeper.finish();
                return iced::exit();
            }
            // Others are still to be opened.
            Removed::Tab if self.tabs.is_empty() => return Task::none(),
            Removed::Tab => {}
        }
        self.focus_current()
    }
}

/// Starts the configured shell with `start`, or the default shell when none
/// is configured or the configured one cannot start, so that a mistake in
/// the configuration never leaves the window without a pane. Also returns
/// why the configured shell could not start.
fn start_shell<S, E: std::fmt::Display>(
    configured: Option<ShellCommand>,
    default: impl FnOnce() -> ShellCommand,
    mut start: impl FnMut(ShellCommand) -> Result<S, E>,
) -> (Result<S, E>, Option<String>) {
    let Some(command) = configured else {
        return (start(default()), None);
    };
    match start(command) {
        Ok(session) => (Ok(session), None),
        Err(error) => (start(default()), Some(error.to_string())),
    }
}

/// Those of `directories` that are still there. Looked at on threads of
/// their own and for a limited time: a drive that does not answer must not
/// keep the window from opening. On Windows, none reached through a link,
/// which could lead to a network share.
fn still_there(directories: Vec<std::path::PathBuf>) -> HashSet<std::path::PathBuf> {
    const MOST: usize = 256;
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(1);
    let (sender, receiver) = std::sync::mpsc::channel();
    // A thread for each, so one that does not answer holds up no other.
    let different: HashSet<_> = directories.into_iter().collect();
    let mut waiting = 0;
    for directory in different {
        let sender = sender.clone();
        let started = bounded::start(&bounded::REMEMBERED, MOST, move || {
            let there = !behind_link(&directory) && directory.is_dir();
            let _ = sender.send(there.then_some(directory));
        });
        waiting += usize::from(started);
    }
    let mut found = HashSet::new();
    let deadline = std::time::Instant::now() + LIMIT;
    while waiting > 0 {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Ok(there) = receiver.recv_timeout(left) else {
            break;
        };
        waiting -= 1;
        found.extend(there);
    }
    found
}

/// Whether some part of `path` is a link, looked at from the outside in.
#[cfg(windows)]
fn behind_link(path: &std::path::Path) -> bool {
    let mut parts: Vec<_> = path.ancestors().collect();
    parts.reverse();
    parts.into_iter().any(|part| {
        std::fs::symlink_metadata(part).map_or(true, |metadata| metadata.file_type().is_symlink())
    })
}

/// Opening a link connects to nothing on its own.
#[cfg(not(windows))]
fn behind_link(_path: &std::path::Path) -> bool {
    false
}

/// The directories of a layout.
fn directories(layout: &Layout, found: &mut Vec<std::path::PathBuf>) {
    match layout {
        Layout::Pane(directory) => found.extend(directory.clone()),
        Layout::Split { first, second, .. } => {
            directories(first, found);
            directories(second, found);
        }
    }
}

/// The first of the sessions that ask for the user after the shown one,
/// around the list.
fn next_asking(asks: &[bool], active: usize) -> Option<usize> {
    (1..=asks.len())
        .map(|step| (active + step) % asks.len())
        .find(|&index| asks[index])
}

/// The window's focus, from its events.
fn window_focus((_, event): (iced::window::Id, iced::window::Event)) -> Option<Message> {
    match event {
        iced::window::Event::Opened { size, .. } | iced::window::Event::Resized(size) => {
            Some(Message::WindowSized(size))
        }
        iced::window::Event::CloseRequested => Some(Message::WindowClose),
        iced::window::Event::Focused => Some(Message::WindowFocused(true)),
        iced::window::Event::Unfocused => Some(Message::WindowFocused(false)),
        _ => None,
    }
}

/// Escape closes the session's menu.
fn menu_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        } => Some(Message::SessionMenuEscape),
        _ => None,
    }
}

/// A key press while the welcome of the first start is shown.
fn welcome_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed { key, .. } => Some(Message::WelcomeKey(key)),
        _ => None,
    }
}

/// A key press while the search is open.
fn search_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            ..
        } => Some(Message::SearchKey(
            key,
            modifiers,
            text.map(|text| text.to_string()),
        )),
        _ => None,
    }
}

/// A key press while the settings are open.
fn settings_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed { key, modifiers, .. } => {
            Some(Message::Settings(settings::Event::Key(key, modifiers)))
        }
        _ => None,
    }
}

/// A key press while a session is renamed.
fn rename_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed { key, text, .. } => {
            Some(Message::RenameKey(key, text.map(|text| text.to_string())))
        }
        _ => None,
    }
}

fn session_search_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed { key, text, .. } => Some(Message::SessionSearchKey(
            key,
            text.map(|text| text.to_string()),
        )),
        _ => None,
    }
}

/// Whether `action` withdraws a request to close a pane with a running
/// command. Opening the palette does not, so that "Close pane" can be chosen
/// in it again to confirm.
fn withdraws_close(action: WorkspaceAction) -> bool {
    !matches!(
        action,
        WorkspaceAction::ClosePane | WorkspaceAction::CommandPalette
    )
}

/// Whether a palette command acts on the focused pane, and so may run only
/// on the pane the palette was opened for.
fn acts_on_pane(command: Command) -> bool {
    match command {
        Command::CommandPalette
        | Command::NewTab
        | Command::NextTab
        | Command::PreviousTab
        | Command::CopyConfigPath
        | Command::ReloadConfig
        | Command::NextAttention
        | Command::RenameSession
        | Command::SearchSessions
        | Command::Settings
        | Command::Search
        | Command::ToggleSidebar => false,
        Command::ClosePane
        | Command::SplitRight
        | Command::SplitDown
        | Command::FocusLeft
        | Command::FocusRight
        | Command::FocusUp
        | Command::FocusDown
        | Command::CopyLastCommandLine
        | Command::CopyLastOutput
        | Command::ToggleLastOutput
        | Command::ScrollToBottom
        | Command::PreviousBlock
        | Command::NextBlock
        | Command::PreviousFailed
        | Command::NextFailed
        | Command::Commands
        | Command::CopySelection
        | Command::Paste => true,
    }
}

/// Whether a command from the palette may act on the focused pane `id`: it
/// must be the pane focused when the palette opened.
fn still_target(target: Option<PaneId>, id: PaneId) -> bool {
    target == Some(id)
}

/// Whether pane `id` may handle `message` while `focused` has the focus:
/// keyboard input only reaches the focused pane, and none while the command
/// palette is open.
fn accepts(
    focused: Option<PaneId>,
    palette_open: bool,
    id: PaneId,
    message: &pane::Message,
) -> bool {
    !message.is_keyboard_input() || (focused == Some(id) && !palette_open)
}

/// The keys of a shortcut label such as `Ctrl+Shift+P`, one per keycap;
/// a `+` key stays a key (`Ctrl++` is `Ctrl` and `+`).
fn shortcut_keys(shortcut: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = shortcut;
    while !rest.is_empty() {
        match rest.find('+') {
            // `+` at the start of what is left is the key itself.
            Some(0) => {
                keys.push("+".to_owned());
                rest = rest.get(2..).unwrap_or_default();
            }
            Some(index) => {
                keys.push(rest[..index].to_owned());
                rest = &rest[index + 1..];
            }
            None => {
                keys.push(rest.to_owned());
                rest = "";
            }
        }
    }
    keys
}

/// Asks for a second request before ending a running command, naming the
/// close shortcut in effect, if it has one.
fn close_prompt(shortcut: Option<String>) -> String {
    match shortcut {
        Some(shortcut) => {
            format!("A command is still running: press {shortcut} again to close it")
        }
        None => "A command is still running: choose Close pane again to close it".to_owned(),
    }
}

/// Turns a key press into a message for the open command palette.
fn palette_key(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            ..
        } => Some(Message::PaletteKey(
            key,
            modifiers,
            text.map(|text| text.to_string()),
        )),
        _ => None,
    }
}

/// A key that may be held was pressed or released.
fn key_changed(
    event: iced::Event,
    _status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    use keyboard::key::Named;
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            key: keyboard::Key::Named(key @ (Named::Enter | Named::Escape)),
            ..
        }) => Some(Message::KeyReleased(key)),
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            key: keyboard::Key::Character(ch),
            modifiers,
            ..
        }) if modifiers.control() && matches!(ch.as_str(), "m" | "j" | "M" | "J") => {
            Some(Message::SubmitReleased)
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key @ (Named::Enter | Named::Escape)),
            repeat: false,
            ..
        }) => Some(Message::KeyPressed(key)),
        _ => None,
    }
}

/// Keys while the question about a paste is open.
fn paste_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed { key, repeat, .. } => Some(Message::PasteKey(key, repeat)),
        _ => None,
    }
}

/// Keys while the list of commands is open.
fn blocks_key_press(event: keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            ..
        } => Some(Message::BlocksKey(
            key,
            modifiers,
            text.map(|text| text.to_string()),
        )),
        _ => None,
    }
}

/// Reports changes to the configuration file, checked every
/// [`CONFIG_CHECK_INTERVAL`] by a background thread.
fn config_listener() -> impl Stream<Item = Message> {
    iced::stream::channel(1, async |mut output| {
        let Some(path) = config_path() else {
            return;
        };
        let (sender, mut changes) = mpsc::unbounded();
        woop_config::watch(path, CONFIG_CHECK_INTERVAL, move || {
            let _ = sender.unbounded_send(());
        });
        while changes.next().await.is_some() {
            if output.send(Message::ConfigChanged).await.is_err() {
                break;
            }
        }
    })
}

/// How often the window looks again at agents that were working.
const ACTIVITY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

/// Wakes the window while symbols wait to be shaped (ADR 0034).
fn glyph_ticker() -> impl Stream<Item = Message> {
    ticker("woop-glyphs", glyphs::INTERVAL, || Message::GlyphTick)
}

/// Wakes the window while an agent works, to notice when it goes quiet (ADR
/// 0033).
fn activity_ticker() -> impl Stream<Item = Message> {
    ticker("woop-activity", ACTIVITY_INTERVAL, || Message::ActivityTick)
}

/// Sends `message` every `interval`, from a thread that ends once the
/// subscription is dropped.
fn ticker(
    name: &'static str,
    interval: std::time::Duration,
    message: fn() -> Message,
) -> impl Stream<Item = Message> {
    iced::stream::channel(1, async move |mut output| {
        let (sender, mut ticks) = mpsc::unbounded();
        let started = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while sender.unbounded_send(()).is_ok() {
                    std::thread::sleep(interval);
                }
            });
        if started.is_err() {
            return;
        }
        while ticks.next().await.is_some() {
            if output.send(message()).await.is_err() {
                break;
            }
            // A slow frame must not leave ticks to catch up with.
            while ticks.try_recv().is_ok() {}
        }
    })
}

/// Brings the clicks on notifications into the iced event loop.
fn notify_listener() -> impl Stream<Item = Message> {
    iced::stream::channel(1, async |mut output| {
        let (sender, mut clicks) = mpsc::unbounded();
        if output.send(Message::NotifyReady(sender)).await.is_err() {
            return;
        }
        while let Some(id) = clicks.next().await {
            if output.send(Message::Notified(id)).await.is_err() {
                break;
            }
        }
    })
}

/// Bridges the sessions' output notifications into the iced event loop.
fn output_listener() -> impl Stream<Item = Message> {
    iced::stream::channel(16, async |mut output| {
        let (sender, mut wakeups) = mpsc::unbounded();
        if output.send(Message::ListenerReady(sender)).await.is_err() {
            return;
        }
        while let Some(id) = wakeups.next().await {
            if output.send(Message::Output(id)).await.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_window_has_round_corners_and_a_shadow_on_windows() {
        use iced::window::settings::platform::CornerPreference;
        let settings = platform_window();
        assert_eq!(settings.corner_preference, CornerPreference::Round);
        assert!(settings.undecorated_shadow);
    }

    fn some_pane(id: PaneId) -> Pane {
        let program = if cfg!(windows) { "cmd.exe" } else { "sh" };
        let size = TerminalSize::new(10, 40);
        let session = woop_term::Session::spawn(&ShellCommand::new(program), size).expect("spawn");
        Pane::new(
            id,
            session,
            size,
            Metrics::measure(view::default_font(), 14.0),
            Arc::new(Bindings::default()),
            None,
            crate::specs::Specs::new(Vec::new()),
        )
    }

    #[test]
    fn the_end_of_the_last_command_follows_each_block() {
        let mut pane = some_pane(9);
        pane.shell_for_tests(shell_integration::Shell::Bash);
        assert_eq!(pane.last_ended(), None, "nothing ran yet");
        // A command is typed and runs; it ends with `code` if given.
        let run = |pane: &mut Pane, code: Option<i32>| {
            for mark in ["A", "B"] {
                pane.prompt_for_tests(mark.as_bytes());
            }
            pane.advance_for_tests(b"ls");
            pane.prompt_for_tests(b"C");
            if let Some(code) = code {
                pane.prompt_for_tests(format!("D;{code}").as_bytes());
            }
        };
        run(&mut pane, Some(0));
        assert!(pane.last_ended().is_some_and(|ended| ended.passed));
        // Asked again with nothing new: the same.
        assert!(pane.last_ended().is_some_and(|ended| ended.passed));
        // Another runs: the last that ended is still shown; then it fails.
        run(&mut pane, None);
        assert!(pane.last_ended().is_some_and(|ended| ended.passed));
        pane.prompt_for_tests(b"D;2");
        let ended = pane.last_ended().expect("ended");
        assert!(!ended.passed && ended.label.contains("Exit 2"), "{ended:?}");
    }

    /// A window whose first tab runs an agent in pane 0, split with a shell
    /// in pane 1, which has the focus; its second tab is shown.
    fn agent_beside_a_shell() -> Woop {
        let mut woop = Woop::new();
        for id in 0..3 {
            woop.panes.insert(id, some_pane(id));
        }
        if let Some(agent) = woop.panes.get_mut(&0) {
            agent.follow_activity();
        }
        let (mut grid, first) = pane_grid::State::new(0);
        let (focus, _) = grid
            .split(pane_grid::Axis::Vertical, first, 1)
            .expect("split");
        let kind = SessionKind::Terminal;
        let name = None;
        woop.tabs.push(Tab {
            id: 0,
            grid,
            focus,
            kind: kind.clone(),
            name: name.clone(),
        });
        let (grid, focus) = pane_grid::State::new(2);
        woop.tabs.push(Tab {
            id: 2,
            grid,
            focus,
            kind,
            name,
        });
        woop.tabs.show(1);
        woop
    }

    #[test]
    fn a_clicked_notification_focuses_its_agent_and_never_a_shell() {
        let mut woop = agent_beside_a_shell();
        drop(woop.update(Message::Notified(0)));
        assert_eq!((woop.tabs.active(), woop.focused()), (0, Some(0)));

        // The agent ended; what is left of its tab is a shell.
        let mut woop = agent_beside_a_shell();
        woop.panes.remove(&0);
        woop.settings = Some(settings::Settings::new(&woop.config));
        drop(woop.update(Message::Notified(0)));
        assert_eq!((woop.tabs.active(), woop.focused()), (1, Some(2)));
        assert!(woop.settings.is_some(), "nothing is closed for it");
    }

    #[test]
    fn going_to_the_session_that_needs_the_user_focuses_its_agent() {
        let mut woop = agent_beside_a_shell();
        if let Some(agent) = woop.panes.get_mut(&0) {
            agent.ask();
        }
        drop(woop.next_attention());
        assert_eq!((woop.tabs.active(), woop.focused()), (0, Some(0)));
    }

    #[test]
    fn the_first_welcome_takes_the_keys_until_it_is_closed_and_is_remembered() {
        let mut woop = agent_beside_a_shell();
        assert!(!woop.welcome, "tests start without it");
        assert!(woop.state().welcomed);
        woop.welcome = true;
        assert!(woop.takes_keys() && !woop.state().welcomed);
        // Typing does not close it, nor reach a shell.
        drop(woop.update(Message::WelcomeKey(keyboard::Key::Character("a".into()))));
        assert!(woop.welcome);
        assert!(
            !accepts(
                woop.focused(),
                woop.takes_keys(),
                2,
                &pane::Message::Key(KeyAction::Input(b"a".to_vec()))
            ),
            "keys go nowhere while it is shown"
        );
        // A theme that cannot be saved (tests have no configuration file)
        // says so in the card, and the theme stays as it was.
        let before = woop.config.theme.clone();
        drop(woop.update(Message::WelcomeTheme("ember")));
        assert!(woop.welcome_error.is_some());
        assert_eq!(woop.config.theme, before);
        drop(woop.update(Message::WelcomeClose));
        assert!(!woop.welcome && !woop.takes_keys());
        assert!(woop.state().welcomed, "seen once is enough");
    }

    #[test]
    fn a_held_key_that_closed_a_panel_reaches_nothing_after_it() {
        use keyboard::key::Named;
        let none = keyboard::Modifiers::empty();
        let now = std::time::Instant::now();
        let typed =
            |bytes: &[u8]| Message::Pane(2, pane::Message::Key(KeyAction::Input(bytes.to_vec())));
        let key = keyboard::Key::Named;
        let open_list = |woop: &mut Woop| {
            woop.block_list = Some(blocklist::BlockList::new(2, &[], view::default_font()));
        };
        let open_palette = |woop: &mut Woop| drop(woop.workspace(WorkspaceAction::CommandPalette));
        let rename = |woop: &mut Woop| woop.renaming = Some((2, "name".into()));
        let search_sessions = |woop: &mut Woop| drop(woop.update(Message::SessionSearchOpen));
        let settings =
            |woop: &mut Woop| woop.settings = Some(settings::Settings::new(&woop.config));
        let menu = |woop: &mut Woop| {
            woop.session_menu = Some(SessionMenu {
                tab: 2,
                place: iced::Point::ORIGIN,
                confirm: None,
            });
        };
        let welcome = |woop: &mut Woop| woop.welcome = true;
        let escape = || key(Named::Escape);
        type Open<'a> = &'a dyn Fn(&mut Woop);
        let cases: Vec<(&str, Open<'_>, Message, Named)> = vec![
            (
                "name",
                &rename,
                Message::RenameKey(key(Named::Enter), None),
                Named::Enter,
            ),
            (
                "name",
                &rename,
                Message::RenameKey(escape(), None),
                Named::Escape,
            ),
            (
                "list",
                &open_list,
                Message::BlocksKey(escape(), none, None),
                Named::Escape,
            ),
            (
                "palette",
                &open_palette,
                Message::PaletteKey(escape(), none, None),
                Named::Escape,
            ),
            (
                "settings",
                &settings,
                Message::Settings(settings::Event::Key(escape(), none)),
                Named::Escape,
            ),
            ("menu", &menu, Message::SessionMenuEscape, Named::Escape),
            (
                "welcome",
                &welcome,
                Message::WelcomeKey(key(Named::Enter)),
                Named::Enter,
            ),
            (
                "welcome",
                &welcome,
                Message::WelcomeKey(escape()),
                Named::Escape,
            ),
            (
                "session search",
                &search_sessions,
                Message::SessionSearchKey(key(Named::Enter), None),
                Named::Enter,
            ),
            (
                "session search",
                &search_sessions,
                Message::SessionSearchKey(escape(), None),
                Named::Escape,
            ),
        ];
        for (name, open, press, held) in cases {
            let mut woop = agent_beside_a_shell();
            open(&mut woop);
            assert!(woop.takes_keys(), "{name}");
            drop(woop.update(press));
            assert!(!woop.takes_keys(), "{name}");
            let encodings: &[&[u8]] = match held {
                Named::Enter => &[b"\r", b"\x1b\r"],
                _ => &[b"\x1b", b"\x1b\x1b"],
            };
            for bytes in encodings {
                assert!(woop.drops_key(&typed(bytes), now), "{name} {bytes:?}");
            }
            assert!(!woop.drops_key(&typed(b"a"), now));
            drop(woop.update(Message::KeyReleased(held)));
            for bytes in encodings {
                assert!(!woop.drops_key(&typed(bytes), now), "{name} {bytes:?}");
            }
        }
    }

    #[test]
    fn what_would_run_is_asked_about_and_sent_only_if_accepted() {
        use keyboard::key::Named;
        let pasted = |text: &str| Message::Pane(2, pane::Message::Pasted(Some(text.into())));
        let key = |key| Message::PasteKey(keyboard::Key::Named(key), false);

        let mut woop = agent_beside_a_shell();
        drop(woop.update(pasted("echo one")));
        assert!(woop.asked_paste.is_none(), "one line waits for Enter");
        assert_eq!(woop.panes[&2].written_for_tests(), [b"echo one".to_vec()]);

        for text in ["ls\n", "ls\r", "a\nb", "a\r\nb"] {
            let mut woop = agent_beside_a_shell();
            drop(woop.update(pasted(text)));
            assert!(woop.asked_paste.is_some() && woop.takes_keys(), "{text:?}");
            assert!(woop.panes[&2].written_for_tests().is_empty(), "{text:?}");
            // At once: there was no time to read it.
            drop(woop.update(key(Named::Enter)));
            assert!(woop.asked_paste.is_some());
            drop(woop.update(key(Named::Escape)));
            assert!(woop.asked_paste.is_none());
            assert!(woop.panes[&2].written_for_tests().is_empty(), "{text:?}");
        }

        // An input method may commit a line break too.
        let mut woop = agent_beside_a_shell();
        let commit = iced::widget::text_editor::Edit::Paste(Arc::new("a\nb".to_owned()));
        let action = iced::widget::text_editor::Action::Edit(commit);
        drop(woop.update(Message::Pane(2, pane::Message::EditorAction(action))));
        assert!(woop.asked_paste.is_some());

        let mut woop = agent_beside_a_shell();
        drop(woop.update(pasted("a\nb")));
        let before = std::time::Instant::now() - std::time::Duration::from_secs(1);
        woop.asked_paste.as_mut().expect("asked").seen(before);
        drop(woop.update(Message::PasteConfirm));
        assert!(woop.asked_paste.is_none());
        assert_eq!(woop.panes[&2].written_for_tests(), [b"a\rb".to_vec()]);
        drop(woop.update(Message::PasteConfirm));
        assert_eq!(woop.panes[&2].written_for_tests().len(), 1);
    }

    #[test]
    fn enter_accepts_a_paste_and_reaches_nothing_after_it() {
        use keyboard::key::Named;
        let mut woop = agent_beside_a_shell();
        let now = std::time::Instant::now();
        let before = now - std::time::Duration::from_secs(1);
        let mut ask = paste::Ask::new(2, "a\nb".into());
        ask.seen(before);
        woop.asked_paste = Some(ask);
        let enter = keyboard::Key::Named(Named::Enter);
        drop(woop.update(Message::PasteKey(enter.clone(), true)));
        assert!(woop.asked_paste.is_some(), "held since before");
        drop(woop.update(Message::PasteKey(enter, false)));
        assert_eq!(woop.panes[&2].written_for_tests(), [b"a\rb".to_vec()]);
        let held = Message::Pane(2, pane::Message::Key(KeyAction::Input(b"\r".to_vec())));
        assert!(woop.drops_key(&held, now));
    }

    #[test]
    fn a_paste_goes_only_to_the_pane_it_was_for() {
        let ask = |woop: &mut Woop| {
            let text = pane::Message::Pasted(Some("a\nb".into()));
            drop(woop.update(Message::Pane(2, text)));
            assert!(woop.asked_paste.is_some());
            let before = std::time::Instant::now() - std::time::Duration::from_secs(1);
            woop.asked_paste.as_mut().expect("asked").seen(before);
        };
        // Its session ended: the question stays, and takes the keys.
        let mut woop = agent_beside_a_shell();
        ask(&mut woop);
        drop(woop.ended(2));
        assert!(woop.takes_keys());
        drop(woop.view());
        drop(woop.update(Message::PasteConfirm));
        for id in [0, 1] {
            assert!(woop.panes[&id].written_for_tests().is_empty());
        }
        // Another one is shown.
        let mut woop = agent_beside_a_shell();
        ask(&mut woop);
        woop.tabs.show(0);
        drop(woop.update(Message::PasteConfirm));
        for id in 0..3 {
            assert!(woop.panes[&id].written_for_tests().is_empty());
        }
        // A notification closes it.
        let mut woop = agent_beside_a_shell();
        ask(&mut woop);
        drop(woop.update(Message::Notified(0)));
        assert!(woop.asked_paste.is_none());
    }

    #[test]
    fn the_editor_takes_several_lines_and_what_does_not_fit_is_asked_about() {
        let mut history = History::default();
        let paste = |text: &str| pane::Message::Pasted(Some(text.into()));
        let mut pane = some_pane(1);
        pane.turn_editor_on_for_tests();
        drop(pane.update(paste("a\nb"), &mut history));
        assert_eq!(pane.take_question(), None);
        assert_eq!(pane.text_for_tests().trim_end(), "a\nb");

        // Too long for the editor, it would go to the shell's line.
        let long = "echo\n".repeat(20_000);
        let mut pane = some_pane(1);
        pane.turn_editor_on_for_tests();
        drop(pane.update(paste(&long), &mut history));
        assert!(pane.take_question().is_some_and(|text| text == long));
        assert!(pane.written_for_tests().is_empty());

        // The editor turned on while the user was asked.
        let mut pane = some_pane(1);
        drop(pane.update(paste("a\nb"), &mut history));
        let text = pane.take_question().expect("asked");
        pane.turn_editor_on_for_tests();
        drop(pane.paste_confirmed(text, &mut history));
        assert!(pane.written_for_tests().is_empty());
        assert_eq!(pane.text_for_tests().trim_end(), "a\nb");
    }

    #[test]
    fn programs_that_tell_a_paste_from_keys_are_not_asked_about() {
        let paste = |pane: &mut Pane| {
            let message = pane::Message::Pasted(Some("a\nb".into()));
            drop(pane.update(message, &mut History::default()));
            pane.take_question().is_some()
        };
        let mut pane = some_pane(1);
        assert!(paste(&mut pane));
        pane.advance_for_tests(b"\x1b[?2004h");
        assert!(!paste(&mut pane));
        assert_eq!(pane.written_for_tests().len(), 1);
        // At the prompt of a shell that never asks for it, output did.
        pane.shell_for_tests(shell_integration::Shell::PowerShell);
        assert!(paste(&mut pane));
        pane.shell_for_tests(shell_integration::Shell::Bash);
        assert!(!paste(&mut pane));
    }

    #[test]
    fn a_shell_that_never_asked_for_the_mode_is_sent_plain_text() {
        // Printed by anything, it stays on; PowerShell would then read the
        // lines as inserted one above the other, and run them backwards.
        let mut history = History::default();
        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::PowerShell);
        pane.advance_for_tests(b"\x1b[?2004h");
        drop(pane.paste_confirmed("a\nb".into(), &mut history));
        assert_eq!(pane.written_for_tests(), [b"a\rb".to_vec()]);

        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::PowerShell);
        pane.advance_for_tests(b"\x1b[?2004h");
        pane.submit_for_tests("cd build\ndel *", &mut history);
        assert_eq!(pane.written_for_tests(), [b"cd build\rdel *\r".to_vec()]);

        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::Bash);
        pane.advance_for_tests(b"\x1b[?2004h");
        pane.submit_for_tests("a\nb", &mut history);
        assert_eq!(
            pane.written_for_tests(),
            [b"\x1b[200~a\nb\x1b[201~\r".to_vec()]
        );
    }

    #[test]
    fn cmd_is_asked_about_whatever_the_mode_says() {
        for (program, always) in [
            (r"C:\Windows\System32\cmd.exe", true),
            (r"C:\x\CMD.EXE", true),
            ("cmd", true),
            (r"C:\x\cmdlet.exe", false),
            (r"C:\x\bash.exe", false),
        ] {
            let mut pane = some_pane(1);
            pane.runs(program);
            pane.advance_for_tests(b"\x1b[?2004h");
            let message = pane::Message::Pasted(Some("a\r\nb".into()));
            drop(pane.update(message, &mut History::default()));
            assert_eq!(pane.take_question().is_some(), always, "{program}");
        }
    }

    #[test]
    fn what_could_never_be_sent_is_not_asked_about() {
        let mut pane = some_pane(1);
        let text = "x\n".repeat(woop_term::MAX_PENDING_INPUT / 2 + 1);
        let message = pane::Message::Pasted(Some(text));
        drop(pane.update(message, &mut History::default()));
        assert_eq!(pane.take_question(), None);
        assert!(pane.written_for_tests().is_empty());
        assert!(pane.hidden_notice().is_some());
    }

    #[test]
    fn the_time_to_read_a_question_starts_once_it_is_seen() {
        use keyboard::key::Named;
        let enter = || Message::PasteKey(keyboard::Key::Named(Named::Enter), false);
        let second = std::time::Duration::from_secs(1);
        let mut woop = agent_beside_a_shell();
        drop(woop.update(Message::Pane(2, pane::Message::Pasted(Some("a\nb".into())))));
        // The window did not draw it, or the button was under the pointer.
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(woop.update(enter()));
        drop(woop.update(Message::PasteConfirm));
        assert!(woop.asked_paste.is_some());
        drop(woop.update(Message::Frame));
        drop(woop.update(enter()));
        drop(woop.update(Message::PasteConfirm));
        assert!(woop.asked_paste.is_some());
        // Coming back to the window starts it again: a key may be held.
        let ask = woop.asked_paste.as_mut().expect("asked");
        ask.seen(std::time::Instant::now() - second);
        drop(woop.update(Message::WindowFocused(true)));
        drop(woop.update(enter()));
        assert!(woop.asked_paste.is_some());
        let ask = woop.asked_paste.as_mut().expect("asked");
        ask.seen(std::time::Instant::now() - second);
        drop(woop.update(Message::PasteConfirm));
        assert_eq!(woop.panes[&2].written_for_tests(), [b"a\rb".to_vec()]);
    }

    #[test]
    fn clicks_and_shortcuts_meant_for_a_session_that_ended_act_on_no_other() {
        let now = std::time::Instant::now();
        let mut woop = agent_beside_a_shell();
        drop(woop.ended(2));
        drop(woop.update(Message::Frame));
        for message in [
            pane::Message::RunClicked,
            pane::Message::EditBlockCommand(1),
            pane::Message::CompletionClicked(0),
            pane::Message::PickFolder,
            pane::Message::Key(KeyAction::Workspace(WorkspaceAction::ClosePane)),
            pane::Message::Key(KeyAction::Command(Command::ClosePane)),
        ] {
            let message = Message::Pane(1, message);
            assert!(woop.drops_key(&message, now), "{message:?}");
            assert!(!woop.drops_key(&message, now + MAX_QUIET), "{message:?}");
        }
        // Read by a pane that no longer has the focus.
        let mut woop = agent_beside_a_shell();
        let tabs = woop.tabs.len();
        for id in [0, 1] {
            let new = pane::Message::Key(KeyAction::Workspace(WorkspaceAction::CommandPalette));
            drop(woop.update(Message::Pane(id, new)));
            assert!(woop.command_palette.is_none());
        }
        assert_eq!(woop.tabs.len(), tabs);
        // Pressed, but handled after the session ended: held like the rest.
        drop(woop.ended(2));
        let enter = keyboard::key::Named::Enter;
        drop(woop.update(Message::KeyPressed(enter)));
        drop(woop.update(Message::Frame));
        let typed = Message::Pane(1, pane::Message::Key(KeyAction::Input(b"\r".to_vec())));
        assert!(woop.drops_key(&typed, now + 2 * MAX_QUIET));
        drop(woop.update(Message::KeyReleased(enter)));
        assert!(!woop.drops_key(&typed, now + 2 * MAX_QUIET));
    }

    #[test]
    fn the_wait_after_a_session_ends_runs_from_when_the_next_one_is_seen() {
        let typed = Message::Pane(1, pane::Message::Key(KeyAction::Input(b"y".to_vec())));
        let mut woop = agent_beside_a_shell();
        drop(woop.ended(2));
        // The window stalls: nothing was drawn, however long it takes.
        let later = std::time::Instant::now() + 10 * MAX_QUIET;
        assert!(woop.drops_key(&typed, later));
        drop(woop.update(Message::Frame));
        let now = std::time::Instant::now();
        assert!(woop.drops_key(&typed, now));
        assert!(!woop.drops_key(&typed, now + QUIET));
    }

    #[test]
    fn a_prompt_that_never_takes_pastes_is_not_believed() {
        let paste = |mark: &[u8]| {
            let mut pane = some_pane(1);
            pane.shell_for_tests(shell_integration::Shell::Bash);
            pane.prompt_for_tests(mark);
            pane.advance_for_tests(b"\x1b[?2004h");
            let message = pane::Message::Pasted(Some("a\nb".into()));
            drop(pane.update(message, &mut History::default()));
            pane.take_question().is_some()
        };
        assert!(paste(b"A;paste=no"));
        assert!(!paste(b"A"));
    }

    #[test]
    fn a_prompt_is_known_before_the_editor_was_ever_on() {
        // What the profile printed left the other screen on, so the editor
        // could not turn on, and forged the mode.
        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::PowerShell);
        pane.forget_integration_for_tests();
        pane.advance_for_tests(b"\x1b[?1049h\x1b[?2004h");
        let message = pane::Message::Pasted(Some("a\nb".into()));
        drop(pane.update(message, &mut History::default()));
        assert!(pane.take_question().is_some());
    }

    #[test]
    fn output_does_not_take_the_editor_from_who_writes_in_it() {
        let mut history = History::default();
        let write = pane::Message::EditorAction(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert('x'),
        ));
        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::Bash);
        let prompt = |pane: &mut Pane, marks: &[&str]| {
            for mark in marks {
                pane.prompt_for_tests(mark.as_bytes());
            }
        };
        prompt(&mut pane, &["A", "B"]);
        pane.observe_for_tests();
        assert!(pane.writes_for_tests());
        drop(pane.update(write.clone(), &mut history));
        // Something in the background takes the other screen.
        pane.advance_for_tests(b"\x1b[?1049h");
        pane.observe_for_tests();
        assert!(pane.writes_for_tests(), "it has text");
        drop(pane.update(write, &mut history));
        assert_eq!(pane.text_for_tests().trim_end(), "xx");
        assert!(pane.written_for_tests().is_empty());
        // Cleared, it goes.
        pane.clear_for_tests();
        pane.observe_for_tests();
        assert!(!pane.writes_for_tests());
        // A command that runs takes it at once.
        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::Bash);
        prompt(&mut pane, &["A", "B"]);
        pane.observe_for_tests();
        pane.edit_for_tests(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Insert('x'),
        ));
        prompt(&mut pane, &["C"]);
        pane.advance_for_tests(b"\x1b[?1049h");
        pane.observe_for_tests();
        assert!(!pane.writes_for_tests());
    }

    #[test]
    fn rows_of_the_history_fill_those_of_the_hidden_prompt() {
        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::Bash);
        pane.advance_for_tests("x\r\n".repeat(30).as_bytes());
        for mark in [&b"A"[..], b"B"] {
            pane.prompt_for_tests(mark);
            if mark == b"A" {
                pane.advance_for_tests(b"$ ");
            }
        }
        pane.observe_for_tests();
        assert_eq!(pane.rows_above_for_tests(), 1);
        // The screen was cleared: what was above it does not come back.
        pane.advance_for_tests(b"\x1b[2J\x1b[Hone\r\n");
        pane.prompt_for_tests(b"A");
        pane.advance_for_tests(b"$ ");
        pane.prompt_for_tests(b"B");
        pane.observe_for_tests();
        assert_eq!(pane.rows_above_for_tests(), 0);
    }

    #[test]
    fn searching_the_sessions_takes_the_keys_and_shows_the_one_found() {
        use keyboard::key::Named;
        let press = |woop: &mut Woop, key: keyboard::Key, text: Option<&str>| {
            drop(woop.update(Message::SessionSearchKey(key, text.map(str::to_owned))));
        };
        let typed = |woop: &mut Woop, text: &str| {
            for ch in text.chars() {
                let key = keyboard::Key::Character(ch.to_string().into());
                press(woop, key, Some(&ch.to_string()));
            }
        };
        let mut woop = agent_beside_a_shell();
        woop.tabs.get_mut(0).expect("tab").name = Some("agent".into());
        woop.tabs.get_mut(2).expect("tab").name = Some("server".into());
        woop.sidebar_open = false;
        drop(woop.update(Message::SessionSearchOpen));
        assert!(woop.sidebar_open && woop.takes_keys());
        assert!(woop.written().is_some(), "an input method writes into it");
        typed(&mut woop, "AGE\u{1b}");
        assert_eq!(woop.session_search.as_deref(), Some("AGE"));
        assert!(woop.panes[&2].written_for_tests().is_empty());
        // Enter shows the session found, and the keys go back to the panes.
        assert_eq!(woop.tabs.active(), 1);
        press(&mut woop, keyboard::Key::Named(Named::Enter), Some("\r"));
        assert_eq!(woop.tabs.active(), 0);
        assert!(woop.session_search.is_none() && !woop.takes_keys());

        // Nothing found: Enter changes nothing; Escape ends the search.
        let mut woop = agent_beside_a_shell();
        drop(woop.update(Message::SessionSearchOpen));
        typed(&mut woop, "zzz");
        press(&mut woop, keyboard::Key::Named(Named::Enter), Some("\r"));
        assert_eq!(woop.tabs.active(), 1);
        drop(woop.update(Message::SessionSearchOpen));
        press(&mut woop, keyboard::Key::Named(Named::Escape), None);
        assert!(woop.session_search.is_none());
        // Nothing searched: Enter ends the search and shows what was shown,
        // even with an agent listed first.
        drop(woop.update(Message::SessionSearchOpen));
        typed(&mut woop, "  ");
        press(&mut woop, keyboard::Key::Named(Named::Enter), Some("\r"));
        assert!(woop.session_search.is_none());
        assert_eq!(woop.tabs.active(), 1);

        // A session clicked while searching ends the search.
        let mut woop = agent_beside_a_shell();
        drop(woop.update(Message::SessionSearchOpen));
        drop(woop.update(Message::SelectTab(0)));
        assert!(woop.session_search.is_none() && !woop.takes_keys());

        // Hiding the sidebar, or opening a session from it, ends the search:
        // no key may go into a search that is not shown, or away from the
        // session just opened.
        let (sender, _) = mpsc::unbounded();
        type End<'a> = (&'a str, &'a dyn Fn(&mut Woop));
        let ends: [End<'_>; 4] = [
            ("sidebar button", &|woop| {
                drop(woop.update(Message::SidebarClicked))
            }),
            ("sidebar shortcut", &|woop| {
                drop(woop.run_command(Command::ToggleSidebar))
            }),
            ("new terminal", &|woop| {
                drop(woop.update(Message::NewTabClicked))
            }),
            ("archived", &|woop| {
                woop.archived.push(Archived {
                    name: "old".into(),
                    directory: None,
                    agent: None,
                    when: 0,
                    named: false,
                });
                drop(woop.update(Message::RestoreArchived(woop.archived[0].clone())));
            }),
        ];
        for (name, end) in ends {
            let mut woop = agent_beside_a_shell();
            woop.output = Some(sender.clone());
            drop(woop.update(Message::SessionSearchOpen));
            end(&mut woop);
            assert!(woop.session_search.is_none(), "{name}");
            assert!(!woop.takes_keys(), "{name}");
        }

        // Not over a question that waits for an answer.
        let mut woop = agent_beside_a_shell();
        drop(woop.update(Message::Pane(2, pane::Message::Pasted(Some("a\nb".into())))));
        drop(woop.update(Message::SessionSearchOpen));
        assert!(woop.session_search.is_none());
    }

    #[test]
    fn what_an_input_method_writes_goes_to_what_takes_text() {
        let woop = agent_beside_a_shell();
        assert!(woop.written().is_none(), "the panes take it themselves");
        let write = |woop: &mut Woop, text: &str| {
            let written = woop.written().expect("takes text");
            drop(woop.update(written(text.to_owned())));
        };
        let mut woop = agent_beside_a_shell();
        woop.renaming = Some((2, "a".into()));
        write(&mut woop, "日本\u{202e}");
        assert_eq!(woop.renaming, Some((2, "a日本".into())));
        let mut woop = agent_beside_a_shell();
        drop(woop.workspace(WorkspaceAction::CommandPalette));
        write(&mut woop, "é");
        let query = woop
            .command_palette
            .as_ref()
            .map(|palette| palette.query().to_owned());
        assert_eq!(query.as_deref(), Some("é"));
        // The palette is over the search: it takes it.
        let mut woop = agent_beside_a_shell();
        woop.search = Some(Search {
            pane: 2,
            text: String::new(),
            found: woop_term::Found::default(),
        });
        write(&mut woop, "漢\u{7}");
        assert_eq!(
            woop.search.as_ref().map(|search| search.text.as_str()),
            Some("漢")
        );
        woop.asked_paste = Some(paste::Ask::new(2, "a\nb".into()));
        assert!(woop.written().is_none());
    }

    #[test]
    fn panes_without_the_focus_share_their_time() {
        let mut printing = Printing::default();
        let now = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        let mut limit = |id, focused, shown, now| printing.limit(id, focused, shown, now);
        assert_eq!(limit(1, true, true, now), ms(4));
        assert_eq!(limit(2, false, true, now), ms(4));
        assert_eq!(limit(3, false, true, now), ms(2));
        // The one with the focus waits for none of them.
        assert_eq!(limit(1, true, true, now), ms(4));
        assert_eq!(limit(4, false, false, now), ms(1));
        for id in 5..42 {
            limit(id, false, false, now);
        }
        assert_eq!(limit(5, false, false, now), ms(4) / 40);
        // Only those that print now count.
        assert_eq!(limit(3, false, true, now + ms(200)), ms(4));
    }

    #[test]
    fn panes_share_the_history_that_is_kept() {
        let lines = |panes: usize, columns| history_lines(std::iter::repeat_n(columns, panes));
        assert_eq!(
            (lines(0, 200), lines(1, 200), lines(6, 200)),
            (10_000, 10_000, 10_000)
        );
        assert_eq!((lines(12, 200), lines(40, 100)), (5_000, 3_000));
        assert_eq!((lines(500, 500), lines(3, 0)), (1_000, 10_000));
        // Given to every pane when one opens, and back when it closes.
        let mut woop = agent_beside_a_shell();
        let kept = |woop: &Woop, id| woop.panes[&id].history_for_tests();
        for id in 10..400 {
            let pane = some_pane(id);
            woop.panes.insert(id, pane);
            if woop.panes.len() > 12 {
                break;
            }
        }
        for pane in woop.panes.values_mut() {
            drop(pane.update(
                pane::Message::Resized(TerminalSize::new(5, 1_000), 8_000.0),
                &mut History::default(),
            ));
        }
        drop(woop.update(Message::Frame));
        let long_ago = std::time::Instant::now() - 2 * SETTLED;
        woop.shorter_since = Some(long_ago);
        drop(woop.update(Message::Frame));
        assert_eq!((kept(&woop, 0), kept(&woop, 10)), (1_000, 1_000));
        // One more, when all are at the least there is.
        woop.panes.insert(500, some_pane(500));
        drop(woop.update(Message::Frame));
        assert_eq!(kept(&woop, 500), 1_000);
        woop.panes.retain(|&id, _| id < 2);
        drop(woop.update(Message::Frame));
        assert_eq!(kept(&woop, 0), 6_000);
    }

    #[test]
    fn sessions_are_opened_again_one_at_a_time_and_in_their_order() {
        let tab = |name: &str| woop_config::state::Tab {
            name: Some(name.to_owned()),
            layout: Layout::Pane(None),
        };
        let names = |woop: &Woop| -> Vec<String> {
            woop.tabs
                .iter()
                .filter_map(|tab| tab.name.clone())
                .collect()
        };
        let open = |active| {
            let mut woop = Woop::new();
            let (sender, _) = mpsc::unbounded();
            woop.output = Some(sender);
            woop.restoring = State {
                tabs: ["a", "b", "c", "d"].map(tab).to_vec(),
                active,
                ..State::default()
            };
            drop(woop.restore());
            woop
        };
        let mut woop = open(2);
        // The one that was shown comes first, and nothing is remembered yet.
        assert_eq!(
            (names(&woop), woop.tabs.active()),
            (vec!["c".to_owned()], 0)
        );
        let mut opened = Vec::new();
        while !woop.to_open.is_empty() {
            drop(woop.update(Message::RestoreNext));
            assert_eq!(woop.tabs[woop.tabs.active()].name.as_deref(), Some("c"));
            opened.push(names(&woop).concat());
        }
        assert_eq!(opened, ["ac", "abc", "abcd"]);
        assert!(woop.opened_from.is_empty());
        // It was closed before the others came: they come all the same.
        let mut woop = open(0);
        let id = woop.tabs[0].id;
        drop(woop.close_pane(id));
        assert!(!woop.is_over(), "the window stays");
        for _ in 0..3 {
            drop(woop.update(Message::RestoreNext));
        }
        assert_eq!(names(&woop).concat(), "bcd");
        // Nothing was remembered: there is one anyway.
        let mut woop = Woop::new();
        woop.restoring = State::default();
        let (sender, _) = mpsc::unbounded();
        woop.output = Some(sender);
        drop(woop.restore());
        assert_eq!(woop.tabs.len(), 1);
    }

    #[test]
    fn tests_have_none_of_the_users_files() {
        assert_eq!(
            (config_path(), state_path(), specs_dir()),
            (None, None, None)
        );
    }

    #[test]
    fn completing_replaces_only_what_was_matched() {
        use shell_integration::Shell::{Bash, PowerShell};
        // A quote that was opened in the line above closes in this one.
        for (shell, text) in [
            (PowerShell, "git --grep \"a `\nb\" comm"),
            (Bash, "A=\"x \\\ny\" git comm"),
            (Bash, "git --grep 'a \\\nb' comm"),
        ] {
            let mut pane = some_pane(1);
            pane.shell_for_tests(shell);
            pane.turn_editor_on_for_tests();
            pane.complete_for_tests(text);
            let after = pane.text_for_tests();
            let kept = text.strip_suffix("comm").expect("what is completed");
            assert!(after.starts_with(kept), "{text:?} became {after:?}");
        }
        let mut pane = some_pane(1);
        pane.shell_for_tests(Bash);
        pane.turn_editor_on_for_tests();
        pane.complete_for_tests("git \\\n  comm");
        assert_eq!(pane.text_for_tests().trim_end(), "git \\\n  commit");
        // Inside a quote opened above nothing is inserted: quoting for a
        // word alone would protect nothing there.
        for text in ["echo \"x \\\ngit comm", "echo \"x\ngit comm"] {
            let mut pane = some_pane(1);
            pane.shell_for_tests(Bash);
            pane.turn_editor_on_for_tests();
            pane.complete_for_tests(text);
            assert_eq!(pane.text_for_tests().trim_end(), text);
        }
    }

    #[test]
    fn a_size_that_does_not_last_forgets_no_history() {
        let mut woop = agent_beside_a_shell();
        let resize = |woop: &mut Woop, id: PaneId, columns: u16| {
            let size = TerminalSize::new(5, columns);
            drop(woop.update(Message::Pane(
                id,
                pane::Message::Resized(size, f32::from(columns)),
            )));
        };
        for id in 0..3 {
            resize(&mut woop, id, 400);
        }
        assert_eq!(woop.panes[&0].history_for_tests(), 10_000);
        // One that was not laid out yet counts for nothing.
        woop.panes.insert(9, some_pane(9));
        drop(woop.update(Message::Frame));
        assert!(woop.shorter_since.is_none());
        // Splitting: for a moment both have all of the width.
        resize(&mut woop, 9, 400);
        assert_eq!(woop.panes[&0].history_for_tests(), 10_000, "for a moment");
        resize(&mut woop, 9, 200);
        resize(&mut woop, 2, 200);
        assert!(woop.shorter_since.is_none());
        // It lasts.
        resize(&mut woop, 9, 1_000);
        let before = std::time::Instant::now() - std::time::Duration::from_secs(2);
        woop.shorter_since = Some(before);
        drop(woop.update(Message::Frame));
        assert_eq!(woop.panes[&0].history_for_tests(), 6_000);
        woop.panes.remove(&9);
        drop(woop.update(Message::Frame));
        assert_eq!(woop.panes[&0].history_for_tests(), 10_000, "at once");
    }

    #[test]
    fn what_is_still_to_be_opened_is_remembered_in_its_place() {
        let tab = |name: &str| woop_config::state::Tab {
            name: Some(name.to_owned()),
            layout: Layout::Pane(None),
        };
        let mut woop = Woop::new();
        let (sender, _) = mpsc::unbounded();
        woop.output = Some(sender);
        woop.restoring = State {
            tabs: ["a", "b", "c", "d"].map(tab).to_vec(),
            active: 2,
            ..State::default()
        };
        drop(woop.restore());
        let remembered = |woop: &Woop| {
            let state = woop.state();
            let names: Vec<String> = state.tabs.into_iter().filter_map(|tab| tab.name).collect();
            (names.concat(), state.active)
        };
        assert_eq!(remembered(&woop), ("abcd".to_owned(), 2));
        drop(woop.update(Message::RestoreNext));
        assert_eq!(remembered(&woop), ("abcd".to_owned(), 2));
        // The user closes one that was opened again, and opens another.
        let id = woop.tabs[0].id;
        drop(woop.close_pane(id));
        drop(woop.new_tab());
        let new = woop.tabs.active();
        let id = woop.tabs[new].id;
        woop.tabs.get_mut(id).expect("new").name = Some("n".to_owned());
        assert_eq!(remembered(&woop), ("bcdn".to_owned(), 3));
        while !woop.to_open.is_empty() {
            drop(woop.update(Message::RestoreNext));
        }
        assert_eq!(remembered(&woop), ("bcdn".to_owned(), 3));
    }

    #[test]
    fn a_held_enter_does_not_confirm_what_it_asked_about() {
        use iced::widget::text_editor::{Action, Edit};
        let mut history = History::default();
        let mut pane = some_pane(1);
        pane.shell_for_tests(shell_integration::Shell::Bash);
        for mark in [&b"A"[..], b"B"] {
            pane.prompt_for_tests(mark);
        }
        pane.observe_for_tests();
        pane.edit_for_tests(Action::Edit(Edit::Insert('x')));
        // Output moved the cursor: the line may not be empty.
        pane.advance_for_tests(b"noise");
        let run = |pane: &mut Pane, history: &mut History| {
            drop(pane.press_enter_for_tests(history));
            pane.written_for_tests().len()
        };
        for _ in 0..20 {
            assert_eq!(run(&mut pane, &mut history), 0, "held down");
        }
        pane.enter_released();
        assert_eq!(run(&mut pane, &mut history), 1);
        // Ctrl+M and Ctrl+J submit too: their release counts.
        let released = |ch: &str, modifiers| {
            let key = keyboard::Key::Character(ch.into());
            let event = keyboard::Event::KeyReleased {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers,
            };
            let window = iced::window::Id::unique();
            let status = iced::event::Status::Ignored;
            key_changed(iced::Event::Keyboard(event), status, window)
        };
        let ctrl = keyboard::Modifiers::CTRL;
        for ch in ["m", "j", "M"] {
            assert!(matches!(released(ch, ctrl), Some(Message::SubmitReleased)));
        }
        assert!(released("m", keyboard::Modifiers::empty()).is_none());
        assert!(released("k", ctrl).is_none());
    }

    #[test]
    fn a_window_too_small_for_anything_keeps_what_it_had() {
        // As a minimised one: no pane counts as not laid out because of it.
        let mut woop = agent_beside_a_shell();
        for id in 0..3 {
            let size = TerminalSize::new(5, 1_000);
            drop(woop.update(Message::Pane(id, pane::Message::Resized(size, 8_000.0))));
        }
        woop.shorter_since = Some(std::time::Instant::now() - 2 * SETTLED);
        drop(woop.update(Message::Frame));
        let kept = woop.panes[&0].history_for_tests();
        assert!(kept < 10_000, "{kept}");
        for id in 0..3 {
            let size = TerminalSize::new(1, 1);
            drop(woop.update(Message::Pane(id, pane::Message::Resized(size, 0.0))));
        }
        assert_eq!(woop.panes[&0].history_for_tests(), kept);
        assert!(woop.panes[&0].is_laid_out());
    }

    #[test]
    fn an_agent_is_not_remembered_and_the_session_before_it_is_shown() {
        let agent = || SessionKind::Agent {
            name: "agent".to_owned(),
            started: std::time::Instant::now(),
            directory: None,
            path: None,
        };
        let remembered = |kinds: &[bool], active: usize| {
            let mut woop = Woop::new();
            for (id, terminal) in (0..).zip(kinds) {
                let kind = if *terminal {
                    SessionKind::Terminal
                } else {
                    agent()
                };
                woop.tabs.push(Tab::new(id, kind));
            }
            woop.tabs.show(active);
            let state = woop.state();
            (state.tabs.len(), state.active)
        };
        assert_eq!(remembered(&[true, true, true], 1), (3, 1));
        assert_eq!(remembered(&[true, true, false], 2), (2, 1));
        assert_eq!(remembered(&[false, true], 0), (1, 0));
        assert_eq!(remembered(&[true, false, true], 2), (2, 1));
        assert_eq!(remembered(&[], 0), (0, 0));
    }

    #[test]
    fn what_is_selected_in_the_editor_can_be_copied_from_the_palette() {
        use iced::widget::text_editor::{Action, Edit};
        let mut pane = some_pane(1);
        assert_eq!(pane.text_to_copy(), None);
        for action in [
            Action::Edit(Edit::Paste(Arc::new("git status".to_owned()))),
            Action::SelectAll,
        ] {
            pane.edit_for_tests(action);
        }
        assert_eq!(pane.text_to_copy().as_deref(), Some("git status"));
    }

    #[test]
    fn a_pane_without_the_panel_says_why_nothing_happened() {
        let mut pane = some_pane(1);
        assert_eq!(pane.hidden_notice(), None);
        drop(pane.update(
            pane::Message::Command(PaneCommand::CopyLastOutput),
            &mut History::default(),
        ));
        assert!(
            pane.hidden_notice()
                .is_some_and(|text| text.contains("integration"))
        );
        // Until something is typed.
        let typed = pane::Message::Key(KeyAction::Input(b"x".to_vec()));
        drop(pane.update(typed, &mut History::default()));
        assert_eq!(pane.hidden_notice(), None);
    }

    #[test]
    fn the_completion_list_closes_with_the_focus() {
        let mut woop = agent_beside_a_shell();
        drop(woop.update(Message::Frame));
        let open = |woop: &mut Woop| {
            woop.panes.get_mut(&2).expect("pane").open_list_for_tests();
        };
        let is_open = |woop: &Woop| woop.panes[&2].is_completing();
        open(&mut woop);
        drop(woop.update(Message::Frame));
        assert!(is_open(&woop), "the focus did not move");
        drop(woop.update(Message::SelectTab(0)));
        assert!(!is_open(&woop));
    }

    #[test]
    fn the_usual_shell_is_looked_for_only_if_it_is_needed() {
        let configured = || Some(ShellCommand::new("bash"));
        let never = || -> ShellCommand { panic!("looked for") };
        let (started, error) = start_shell(configured(), never, |_| Ok::<_, String>(1));
        assert_eq!((started, error), (Ok(1), None));
        let usual = || ShellCommand::new("usual");
        let start = |command: ShellCommand| {
            if command.program == "usual" {
                Ok(2)
            } else {
                Err("broken".to_owned())
            }
        };
        let (started, error) = start_shell(configured(), usual, start);
        assert_eq!((started, error), (Ok(2), Some("broken".to_owned())));
    }

    #[test]
    fn every_kind_of_typing_is_dropped_after_a_session_ends_but_not_shortcuts() {
        use iced::widget::text_editor::{Action, Edit};
        let mut woop = agent_beside_a_shell();
        woop.tabs.show(0);
        drop(woop.focus_pane(0));
        drop(woop.ended(0));
        let now = std::time::Instant::now();
        let pane = |message| Message::Pane(1, message);
        let text = pane::Message::EditorAction(Action::Edit(Edit::Insert('y')));
        assert!(woop.drops_key(&pane(text), now));
        let bytes = KeyAction::Input(b"\x04".to_vec());
        assert!(woop.drops_key(&pane(pane::Message::Key(bytes.clone())), now));
        let shortcut = KeyAction::Workspace(WorkspaceAction::NextTab);
        assert!(!woop.drops_key(&pane(pane::Message::Key(shortcut)), now));
        // Held down, it goes on being dropped for as long as it repeats.
        drop(woop.update(Message::Frame));
        let start = woop.quiet_until.expect("quiet");
        for _ in 0..20 {
            let at = woop.quiet_until.expect("quiet") - std::time::Duration::from_millis(10);
            assert!(woop.drops_key(&pane(pane::Message::Key(bytes.clone())), at));
            woop.stay_quiet(at);
        }
        assert!(woop.quiet_until.expect("quiet") > start);
        // Not for ever.
        for _ in 0..500 {
            let at = woop.quiet_until.expect("quiet") - std::time::Duration::from_millis(10);
            woop.stay_quiet(at);
        }
        assert!(woop.quiet_until.expect("quiet") <= start + MAX_QUIET);
    }

    #[test]
    fn a_missed_release_does_not_keep_a_key_held() {
        use keyboard::key::Named;
        let mut woop = agent_beside_a_shell();
        // The release was read before the press that closes the panel.
        woop.renaming = Some((2, "name".into()));
        drop(woop.update(Message::KeyPressed(Named::Enter)));
        drop(woop.update(Message::KeyReleased(Named::Enter)));
        let enter = keyboard::Key::Named(Named::Enter);
        drop(woop.update(Message::RenameKey(enter, None)));
        drop(woop.update(Message::KeyPressed(Named::Enter)));
        drop(woop.update(Message::KeyReleased(Named::Enter)));
        assert!(woop.held.is_empty(), "one press at most is lost");
        drop(woop.update(Message::KeyPressed(Named::Enter)));
        // It never came: pressed twice without one.
        woop.hold(Named::Enter);
        drop(woop.update(Message::KeyPressed(Named::Enter)));
        assert!(woop.held.is_empty());
        // The press that closes the panel, read before it is closed.
        let mut woop = agent_beside_a_shell();
        woop.renaming = Some((2, "name".into()));
        drop(woop.update(Message::KeyPressed(Named::Enter)));
        let enter = keyboard::Key::Named(Named::Enter);
        drop(woop.update(Message::RenameKey(enter, None)));
        assert_eq!(woop.held, [Named::Enter], "it is down");
    }

    #[test]
    fn only_keys_that_are_down_are_held() {
        use keyboard::key::Named;
        let now = std::time::Instant::now();
        let typed =
            |bytes: &[u8]| Message::Pane(1, pane::Message::Key(KeyAction::Input(bytes.to_vec())));
        // Closed with its own shortcut: the next Escape is a real one.
        let mut woop = agent_beside_a_shell();
        drop(woop.workspace(WorkspaceAction::CommandPalette));
        let key = keyboard::Key::Character("p".into());
        let mut modifiers = keyboard::Modifiers::SHIFT;
        modifiers |= if cfg!(target_os = "macos") {
            keyboard::Modifiers::LOGO
        } else {
            keyboard::Modifiers::CTRL
        };
        drop(woop.update(Message::PaletteKey(key, modifiers, None)));
        assert!(!woop.takes_keys());
        assert!(!woop.drops_key(&typed(b"\x1b"), now));
        // A session that ends: Enter only if it is down.
        for down in [true, false] {
            let mut woop = agent_beside_a_shell();
            woop.tabs.show(0);
            drop(woop.focus_pane(0));
            drop(woop.update(Message::KeyPressed(Named::Enter)));
            if !down {
                drop(woop.update(Message::KeyReleased(Named::Enter)));
            }
            drop(woop.ended(0));
            drop(woop.update(Message::Frame));
            assert_eq!(woop.drops_key(&typed(b"\r"), now + QUIET * 3), down);
            drop(woop.update(Message::KeyReleased(Named::Enter)));
            assert!(!woop.drops_key(&typed(b"\r"), now + QUIET * 3));
        }
    }

    #[test]
    fn what_is_typed_when_a_session_ends_does_not_reach_the_next_one() {
        let typed = || Message::Pane(1, pane::Message::Key(KeyAction::Input(b"y".to_vec())));
        // The agent had the focus, and ended by itself.
        let mut woop = agent_beside_a_shell();
        woop.tabs.show(0);
        drop(woop.focus_pane(0));
        drop(woop.ended(0));
        drop(woop.update(Message::Frame));
        let now = std::time::Instant::now();
        assert_eq!(woop.focused(), Some(1));
        assert!(woop.drops_key(&typed(), now));
        assert!(!woop.drops_key(&typed(), now + QUIET));
        // Another one ended: nothing changes for who is typing here.
        let mut woop = agent_beside_a_shell();
        drop(woop.ended(0));
        drop(woop.update(Message::Frame));
        assert_eq!(woop.focused(), Some(2));
        assert!(!woop.drops_key(&typed(), now));
    }

    #[test]
    fn an_archived_session_keeps_what_it_was_and_opens_again() {
        let mut woop = agent_beside_a_shell();
        let here = std::env::temp_dir();
        let encoded: String = here
            .to_string_lossy()
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() {
                    char::from(byte).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect();
        let pane = woop.panes.get_mut(&2).expect("pane");
        pane.shell_for_tests(shell_integration::Shell::Bash);
        pane.prompt_for_tests(format!("A;cwd={encoded}").as_bytes());
        let directory = pane.current_directory();
        assert!(directory.is_some(), "the shell said where it is");
        woop.tabs.get_mut(2).expect("tab").name = Some("server".to_owned());
        let archive = |woop: &mut Woop, tab| {
            woop.session_menu = Some(SessionMenu {
                tab,
                place: iced::Point::ORIGIN,
                confirm: None,
            });
            drop(woop.update(Message::SessionAction(sidebar::SessionAction::Archive)));
        };
        // Something may run in the other one: it asks first.
        archive(&mut woop, 0);
        assert!(woop.archived.is_empty());
        assert!(woop.tabs.index_of(0).is_some());
        drop(woop.update(Message::SessionMenuClose));
        archive(&mut woop, 2);
        assert!(woop.tabs.index_of(2).is_none(), "it was closed");
        let kept = Archived {
            name: "server".to_owned(),
            directory,
            agent: None,
            when: woop.archived[0].when,
            named: true,
        };
        assert_eq!(woop.archived, std::slice::from_ref(&kept));
        assert!(woop.archived[0].when > 0);
        assert_eq!(woop.state().archived, [kept]);
        // Opened again: shown, with its name, and no longer archived.
        let (sender, _) = mpsc::unbounded();
        woop.output = Some(sender);
        let before = woop.tabs.len();
        // Its folder is looked for off the window's thread: nothing opens
        // until the answer comes.
        let session = woop.archived[0].clone();
        drop(woop.update(Message::RestoreArchived(session.clone())));
        assert_eq!(woop.tabs.len(), before);
        let folder = session.directory.clone();
        drop(woop.update(Message::ArchivedChecked(session, folder)));
        assert_eq!(woop.tabs.len(), before + 1);
        assert_eq!(
            woop.tabs.shown().and_then(|tab| tab.name.as_deref()),
            Some("server")
        );
        assert!(woop.archived.is_empty());
        // A name Woop chose is not fixed: it is chosen again.
        woop.archived.push(Archived {
            name: "Terminal".to_owned(),
            directory: None,
            agent: None,
            when: 0,
            named: false,
        });
        drop(woop.update(Message::RestoreArchived(woop.archived[0].clone())));
        assert_eq!(woop.tabs.shown().map(|tab| tab.name.is_none()), Some(true));
        // An agent that is not installed stays archived, and is reported.
        woop.archived.push(Archived {
            name: "ghost".to_owned(),
            directory: None,
            agent: Some("ghost".to_owned()),
            when: 0,
            named: false,
        });
        // Before the installed agents are known, it waits for them.
        drop(woop.update(Message::RestoreArchived(woop.archived[0].clone())));
        assert_eq!(woop.archived.len(), 1);
        assert!(woop.agent_error.is_none() && woop.waiting_archived.is_some());
        let search = woop.agent_searches;
        drop(woop.update(Message::AgentsFound(search, Vec::new())));
        assert!(woop.waiting_archived.is_none());
        assert_eq!(woop.archived.len(), 1);
        assert!(woop.agent_error.is_some());
        // A click meant for a session that is no longer in the list acts on
        // none, even on one that took its place.
        let ghost = woop.archived[0].clone();
        let gone = Archived {
            name: "gone".to_owned(),
            ..ghost.clone()
        };
        drop(woop.update(Message::ForgetArchived(gone.clone())));
        drop(woop.update(Message::RestoreArchived(gone)));
        assert_eq!(woop.archived, std::slice::from_ref(&ghost));
        drop(woop.update(Message::ForgetArchived(ghost)));
        assert!(woop.archived.is_empty());
    }

    #[test]
    fn archived_sessions_are_bounded_the_latest_first() {
        let mut woop = agent_beside_a_shell();
        for name in 0..woop_config::state::MAX_ARCHIVED + 5 {
            woop.tabs.get_mut(2).expect("tab").name = Some(name.to_string());
            woop.archive(1);
        }
        assert_eq!(woop.archived.len(), woop_config::state::MAX_ARCHIVED);
        let last = woop_config::state::MAX_ARCHIVED + 4;
        assert_eq!(woop.archived[0].name, last.to_string());
    }

    #[test]
    fn a_menu_whose_session_ended_keeps_the_keys_until_it_is_closed() {
        let mut woop = agent_beside_a_shell();
        woop.session_menu = Some(SessionMenu {
            tab: 99,
            place: iced::Point::ORIGIN,
            confirm: None,
        });
        drop(woop.update(Message::Frame));
        assert!(woop.takes_keys());
        drop(woop.update(Message::SessionMenuClose));
        assert!(!woop.takes_keys());
    }

    #[test]
    fn a_click_shows_the_session_that_was_clicked_or_none() {
        // The first tab ended after the sidebar was drawn.
        let mut woop = agent_beside_a_shell();
        for pane in [0, 1] {
            woop.tabs.remove(pane);
        }
        woop.tabs.show(0);
        drop(woop.update(Message::SelectTab(2)));
        assert_eq!(woop.focused(), Some(2));
        // It was the one clicked: nothing is shown in its place.
        let mut woop = agent_beside_a_shell();
        woop.tabs.remove(2);
        woop.tabs.show(0);
        woop.settings = Some(settings::Settings::new(&woop.config));
        drop(woop.update(Message::SelectTab(2)));
        assert!(woop.settings.is_some());
        drop(woop.update(Message::SessionMenu(2, iced::Point::ORIGIN)));
        assert!(woop.session_menu.is_none());
        assert_eq!(woop.focused(), Some(1));
    }

    #[test]
    fn a_list_whose_pane_ended_keeps_the_keys_until_it_is_closed() {
        let mut woop = Woop::new();
        woop.block_list = Some(blocklist::BlockList::new(7, &[], view::default_font()));
        drop(woop.update(Message::Frame));
        assert!(woop.takes_keys(), "keys would reach another shell");
        let enter = keyboard::Key::Named(keyboard::key::Named::Enter);
        let press = |key| Message::BlocksKey(key, keyboard::Modifiers::empty(), None);
        drop(woop.update(press(enter)));
        assert!(woop.takes_keys());
        let escape = keyboard::Key::Named(keyboard::key::Named::Escape);
        drop(woop.update(press(escape)));
        assert!(!woop.takes_keys());
    }

    #[test]
    fn only_directories_that_are_there_are_opened_again() {
        let here = std::env::temp_dir().join(format!("woop-restore-{}", std::process::id()));
        std::fs::create_dir_all(&here).expect("create");
        let here = std::fs::canonicalize(&here).expect("path");
        // Without the `\\?\` that Windows adds.
        let text = here.to_string_lossy().replace(r"\\?\", "");
        let here = std::path::PathBuf::from(text);
        let gone = here.join("gone");
        let found = still_there(vec![here.clone(), gone.clone()]);
        assert!(found.contains(&here) && !found.contains(&gone), "{found:?}");
        let nested = Layout::Split {
            stacked: false,
            ratio: 0.5,
            first: Box::new(Layout::Pane(Some(here.clone()))),
            second: Box::new(Layout::Pane(None)),
        };
        let mut all = Vec::new();
        directories(&nested, &mut all);
        assert_eq!(all, [here]);
    }

    #[test]
    fn the_next_session_that_asks_is_searched_around_the_list() {
        assert_eq!(next_asking(&[true, false, true], 0), Some(2));
        assert_eq!(next_asking(&[true, false, true], 2), Some(0));
        assert_eq!(next_asking(&[false, true], 1), Some(1));
        assert_eq!(next_asking(&[false, false], 0), None);
        assert_eq!(next_asking(&[], 0), None);
    }

    #[test]
    fn keyboard_input_only_reaches_the_focused_pane() {
        use keys::KeyAction;
        let typed = pane::Message::Key(KeyAction::Input(b"rm -rf build\r".to_vec()));
        assert!(accepts(Some(1), false, 1, &typed));
        // Read by pane 1 just before the focus moved to pane 2.
        assert!(!accepts(Some(2), false, 1, &typed));
        assert!(!accepts(None, false, 1, &typed));
        assert!(!accepts(
            Some(2),
            false,
            1,
            &pane::Message::Pasted(Some("text".into()))
        ));
        assert!(!accepts(
            Some(2),
            false,
            1,
            &pane::Message::Key(KeyAction::Paste)
        ));
        // Clicks and output-driven updates are not keyboard input: a click
        // focuses its pane first.
        assert!(accepts(Some(2), false, 1, &pane::Message::PasteClicked));
        assert!(accepts(Some(2), false, 1, &pane::Message::Scroll(3)));
        assert!(accepts(
            Some(2),
            false,
            1,
            &pane::Message::Resized(TerminalSize::new(10, 40), 400.0)
        ));
        // The open command palette takes every key, even from the focused
        // pane, while output still reaches it.
        assert!(!accepts(Some(1), true, 1, &typed));
        assert!(accepts(Some(1), true, 1, &pane::Message::Scroll(3)));
    }

    #[test]
    fn palette_commands_act_only_on_the_pane_they_were_opened_for() {
        assert!(still_target(Some(1), 1));
        // Pane 1 closed while the palette was open; pane 2 got the focus.
        assert!(!still_target(Some(1), 2));
        assert!(!still_target(None, 2));
    }

    #[test]
    fn workspace_commands_from_the_palette_need_their_pane() {
        // Closing, splitting and moving the focus act on a pane: they must
        // not reach a sibling that got the focus when the target closed.
        for command in [
            Command::ClosePane,
            Command::SplitRight,
            Command::SplitDown,
            Command::FocusLeft,
            Command::FocusDown,
            Command::Paste,
        ] {
            assert!(acts_on_pane(command), "{command:?}");
        }
        for command in [Command::NewTab, Command::NextTab, Command::ReloadConfig] {
            assert!(!acts_on_pane(command), "{command:?}");
        }
    }

    #[test]
    fn opening_the_palette_keeps_a_close_request() {
        // Otherwise "Close pane" chosen in the palette asks again forever.
        assert!(!withdraws_close(WorkspaceAction::CommandPalette));
        assert!(!withdraws_close(WorkspaceAction::ClosePane));
        assert!(withdraws_close(WorkspaceAction::NewTab));
        assert!(withdraws_close(WorkspaceAction::SplitRight));
        assert!(withdraws_close(WorkspaceAction::Focus(Direction::Left)));
    }

    #[test]
    fn shortcuts_split_into_keycaps() {
        assert_eq!(shortcut_keys("Ctrl+Shift+P"), ["Ctrl", "Shift", "P"]);
        assert_eq!(shortcut_keys("Cmd+C"), ["Cmd", "C"]);
        assert_eq!(shortcut_keys("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(shortcut_keys("Ctrl+Shift++"), ["Ctrl", "Shift", "+"]);
        assert_eq!(shortcut_keys("F5"), ["F5"]);
        assert!(shortcut_keys("").is_empty());
    }

    #[test]
    fn the_close_request_names_the_shortcut_in_effect() {
        assert_eq!(
            close_prompt(Some("Ctrl+Shift+Q".to_owned())),
            "A command is still running: press Ctrl+Shift+Q again to close it"
        );
        // With the shortcut removed, the palette is the way to confirm.
        assert!(close_prompt(None).contains("choose Close pane again"));
    }

    #[test]
    fn a_shell_that_cannot_start_falls_back_to_the_default() {
        let configured = ShellCommand::new("no-such-shell");
        let mut tried = Vec::new();
        let (started, error) = start_shell(
            Some(configured.clone()),
            ShellCommand::default_shell,
            |command| {
                tried.push(command.clone());
                if command == ShellCommand::default_shell() {
                    Ok("session")
                } else {
                    Err("not found")
                }
            },
        );
        assert_eq!(started, Ok("session"));
        assert_eq!(error.as_deref(), Some("not found"));
        assert_eq!(tried, [configured, ShellCommand::default_shell()]);

        // A shell that starts is used, and nothing is reported.
        let (started, error) = start_shell(
            Some(ShellCommand::new("sh")),
            ShellCommand::default_shell,
            |_| Ok::<_, &str>(1),
        );
        assert_eq!((started, error), (Ok(1), None));
        let (_, error) = start_shell(None, ShellCommand::default_shell, |_| {
            Err::<(), _>("broken")
        });
        assert_eq!(error, None, "only the configured shell is reported");
    }
}
