//! One terminal of the window: a shell session, its grid and its command
//! editor (ADR 0019).

use std::sync::Arc;
use std::time::Instant;

use iced::widget::text_editor::{self, Content};
use iced::widget::{canvas, column, container, stack};
use iced::{Element, Length, Task, clipboard};
use woop_term::{
    Found, Query, Screen, SelectionKind, SelectionPoint, Session, TerminalEvent, TerminalSize,
    input,
};

use woop_term::shell_integration::Shell;

use crate::activity::Activity;
use crate::bindings::Bindings;
use woop_config::spec::Arg;

use crate::completion;
use crate::editor;
use crate::gate::{self, Consumed, Gate};
use crate::glyphs::Glyphs;
use crate::history::History;
use crate::keys::{self, EditorKey, KeyAction};
use crate::lookup;
use crate::specs::{self, Specs};
use crate::theme::Palette;
use crate::view::{BlockTools, Metrics, TerminalView};

/// After this long, a listing opens the completion list instead of
/// inserting its only match (ADR 0023).
const LATE_LISTING: std::time::Duration = std::time::Duration::from_millis(300);

/// Identifies a pane for as long as the window runs.
pub type PaneId = u64;

/// Messages handled by a pane.
#[derive(Debug, Clone)]
pub enum Message {
    /// A key was pressed on the grid.
    Key(KeyAction),
    /// The mouse wheel scrolled by a number of lines (positive is up).
    Scroll(i32),
    /// The grid area changed size, or only its width in pixels.
    Resized(TerminalSize, f32),
    /// Clipboard contents arrived for pasting.
    Pasted(Option<String>),
    /// The left button was pressed: start a new selection.
    SelectionStarted(SelectionPoint, SelectionKind),
    /// The mouse moved while selecting.
    SelectionExtended(SelectionPoint),
    /// A block's bar was clicked: select that block's output.
    SelectBlockOutput(u64),
    /// A block's bar was double-clicked: collapse or expand its output.
    ToggleCollapse(u64),
    /// A block's bar was Alt+clicked: copy its command.
    CopyBlockCommand(u64),
    /// A block's action: copy its output.
    CopyBlockOutput(u64),
    /// A block's action: bring its command to the editor.
    EditBlockCommand(u64),
    /// The button that runs the command was clicked.
    RunClicked,
    /// The directory was clicked: choose another.
    PickFolder,
    /// A folder was chosen, or none.
    FolderPicked(Option<std::path::PathBuf>),
    /// The strip with a command was clicked: go to its prompt.
    StripClicked,
    /// The git branch of the directory was read.
    Branch(u64, Option<String>),
    /// The command editor's text or cursor changed through the mouse or an
    /// input method.
    EditorAction(text_editor::Action),
    /// A key was pressed in the command editor; what it means is decided
    /// when the message is handled ([`Pane::editor_press`]).
    EditorPress(text_editor::KeyPress),
    /// The command editor's panel was clicked: keep the keyboard on it.
    FocusEditor,
    /// The pane was right-clicked: paste the clipboard.
    PasteClicked,
    /// A command chosen in the command palette.
    Command(PaneCommand),
    /// A directory listing for completion request `0` arrived (ADR 0023).
    Listed(u64, Arc<[completion::Entry]>),
    /// An entry of the completion list was clicked.
    CompletionClicked(usize),
}

/// Commands from the command palette that act on one pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneCommand {
    /// Copy the last finished command.
    CopyLastCommand,
    /// Copy the output of the last finished command.
    CopyLastOutput,
    /// Collapse or expand the output of the last finished command.
    ToggleLastOutput,
    /// Move the view back to the latest output.
    ScrollToBottom,
}

impl Message {
    /// Whether the message comes from a click on the pane, which gives it
    /// the focus.
    pub fn is_click(&self) -> bool {
        matches!(
            self,
            Self::SelectionStarted(..)
                | Self::SelectBlockOutput(_)
                | Self::ToggleCollapse(_)
                | Self::CopyBlockCommand(_)
                | Self::CopyBlockOutput(_)
                | Self::EditBlockCommand(_)
                | Self::FocusEditor
                | Self::RunClicked
                | Self::PickFolder
                | Self::StripClicked
                | Self::PasteClicked
                | Self::CompletionClicked(_)
        )
    }

    /// Whether the message carries input for the shell or the editor typed
    /// or pasted with the keyboard. Such input is meant for the pane that
    /// has the focus; it is dropped if the focus moved before it was
    /// handled (ADR 0019).
    pub fn is_keyboard_input(&self) -> bool {
        matches!(
            self,
            Self::Key(_) | Self::EditorPress(_) | Self::EditorAction(_) | Self::Pasted(_)
        )
    }
}

/// The last block of a pane, by its number and state, if there is one.
type LastBlock = Option<(u64, woop_term::BlockState)>;

/// A shell session and everything shown for it.
pub struct Pane {
    id: PaneId,
    session: Session,
    screen: Screen,
    size: TerminalSize,
    metrics: Metrics,
    cache: canvas::Cache,
    title: Option<String>,
    /// Text of the command editor (ADR 0016).
    editor: Content,
    /// The editor turned on at least once (the shell has integration), so
    /// its panel is shown from then on.
    integration: bool,
    /// Which prompt the editor takes the keys for.
    gate: Gate,
    /// Lines of text the editor's panel has room for. It grows while
    /// editing and shrinks back at a new prompt or once the editor is empty.
    panel_lines: usize,
    /// A message shown on the panel until the text changes.
    notice: Option<&'static str>,
    /// Text that was pasted and that the user is to be asked about.
    to_ask: Option<String>,
    /// It runs `cmd.exe`.
    is_cmd: bool,
    #[cfg(test)]
    written: Vec<Vec<u8>>,
    /// The keyboard shortcuts in effect (ADR 0021).
    bindings: Arc<Bindings>,
    /// Output arrived while the pane was not shown: `screen` is out of date
    /// until it is shown again.
    stale: bool,
    /// The shell the pane runs, if Woop has an integration for it: it
    /// decides quoting and which history file applies.
    shell: Option<Shell>,
    /// The completion list, while it is open (ADR 0023).
    completion: Option<completion::List>,
    /// A completion waiting for a directory listing.
    pending: Option<Pending>,
    /// Identifies completion requests, so that late listings are dropped.
    requests: u64,
    /// A directory listing is running. Only one runs at a time, so a hung
    /// file system blocks one thread, not one per Tab.
    listing: bool,
    /// The command specifications in effect (ADR 0024).
    specs: Arc<Specs>,
    /// Rows of the snapshot in use ([`crate::view::used_rows`]).
    used_rows: usize,
    /// Rows of the history shown where those of the hidden prompt would be.
    above: Option<Screen>,
    /// Its width in pixels, once it was laid out.
    width: f32,
    /// Lines of scrollback it keeps.
    history_lines: usize,
    /// The shift and focus the cached drawing was made with.
    drawn: std::cell::Cell<Option<(usize, bool, bool)>>,
    /// The last block when the label of the last command's end was made,
    /// and that label: made again only when a block starts or ends.
    ended: std::cell::RefCell<Option<(LastBlock, Option<editor::Ended>)>>,
    /// The symbols of the snapshot shaped with fallback fonts (ADR 0034).
    glyphs: Glyphs,
    /// What is searched in the pane.
    search: Option<Query>,
    /// What is suggested to follow the line, and the line it is for.
    suggestion: Option<String>,
    suggested_for: Option<String>,
    /// The block whose prompt is above the view, and its command.
    strip: Option<(u64, String, Option<String>)>,
    /// That block is in view now.
    strip_shown: bool,
    /// The git branch of the directory, at the last prompt.
    branch: Option<String>,
    /// Counts prompts, so that only the last one's branch is shown.
    branch_reads: u64,
    /// A branch is being read: a slow disk does not pile up threads.
    reading_branch: bool,
    /// The last block that was submitted, and its command.
    last_command: Option<(u64, String)>,
    /// What the program is doing, for agent sessions only (ADR 0033).
    activity: Option<Activity>,
}

/// A completion waiting for its directory listing.
struct Pending {
    id: u64,
    /// The editor's text and cursor when Tab was pressed; the listing is
    /// dropped if they changed meanwhile.
    text: String,
    cursor: text_editor::Position,
    path: completion::PathRequest,
    /// Completions known without reading anything (subcommands, options).
    known: Vec<completion::Candidate>,
    /// What the listing is for.
    want: Want,
    history: Vec<completion::Candidate>,
    /// When Tab was pressed.
    asked: std::time::Instant,
}

/// What a listing is turned into.
#[derive(Debug, Clone, Copy)]
enum Want {
    /// Paths, possibly only directories.
    Paths { only_directories: bool },
    /// Plain names (git refs, SSH hosts).
    Names,
}

/// What is read off the interface thread for a completion.
#[derive(Debug)]
enum Lookup {
    /// A directory's entries that start with this, whatever its case or not.
    Directory(std::path::PathBuf, String, bool),
    /// Names of the git repository containing this directory.
    Git(std::path::PathBuf, lookup::GitNames),
    /// Hosts from the SSH configuration under this home directory.
    SshHosts(std::path::PathBuf),
}

impl Pane {
    /// Wraps a session that was just started, at `size`.
    pub fn new(
        id: PaneId,
        session: Session,
        size: TerminalSize,
        metrics: Metrics,
        bindings: Arc<Bindings>,
        shell: Option<Shell>,
        specs: Arc<Specs>,
    ) -> Self {
        Self {
            id,
            screen: session.terminal().screen(),
            session,
            size,
            metrics,
            cache: canvas::Cache::new(),
            title: None,
            editor: Content::new(),
            integration: false,
            gate: Gate::default(),
            panel_lines: 1,
            notice: None,
            to_ask: None,
            is_cmd: false,
            #[cfg(test)]
            written: Vec::new(),
            bindings,
            stale: false,
            shell,
            completion: None,
            pending: None,
            requests: 0,
            listing: false,
            used_rows: 0,
            above: None,
            width: 0.0,
            history_lines: 10_000,
            drawn: std::cell::Cell::new(None),
            ended: std::cell::RefCell::new(None),
            glyphs: Glyphs::default(),
            search: None,
            suggestion: None,
            suggested_for: None,
            strip: None,
            strip_shown: false,
            branch: None,
            branch_reads: 0,
            reading_branch: false,
            last_command: None,
            activity: None,
            specs,
        }
    }

    /// Uses new command specifications, after they were read again.
    pub fn set_specs(&mut self, specs: Arc<Specs>) {
        self.specs = specs;
    }

    /// Brings the snapshot up to date if output arrived while the pane was
    /// hidden; call it before the pane is drawn again.
    pub fn show(&mut self) {
        if self.stale {
            self.refresh();
        }
    }

    /// Whether symbols on the screen wait to be shaped (ADR 0034).
    pub fn glyphs_pending(&self) -> bool {
        self.glyphs.pending()
    }

    /// Shapes some more of the symbols that wait.
    pub fn shape_more_glyphs(&mut self) {
        if self.glyphs.step(&self.screen, self.metrics.font) {
            self.cache.clear();
        }
    }

    /// The title the running program set, if any.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref().filter(|title| !title.is_empty())
    }

    /// Draws the pane again with a new font, after the configuration
    /// changed; the grid is measured again on its next layout. Colours are
    /// read when drawing, so this also applies new colours, and the new
    /// keyboard shortcuts.
    pub fn restyle(&mut self, metrics: Metrics, bindings: Arc<Bindings>) {
        self.bindings = bindings;
        self.metrics = metrics;
        // With another font every symbol is shaped again.
        self.glyphs.clear();
        self.glyphs.step(&self.screen, self.metrics.font);
        self.cache.clear();
    }

    /// The size of the grid.
    pub fn size(&self) -> TerminalSize {
        self.size
    }

    /// Whether the shell has exited.
    pub fn is_closed(&self) -> bool {
        self.session.is_closed()
    }

    /// The directory the shell reported it is in (ADR 0022), if it still
    /// exists, for new panes to start there.
    pub fn current_directory(&self) -> Option<std::path::PathBuf> {
        self.session
            .terminal()
            .current_directory()
            .map(native_path)
            .filter(|directory| directory.is_absolute() && answers(directory))
    }

    /// Whether closing the pane could end a running command, so the user
    /// must confirm. Without shell integration Woop cannot tell, so it
    /// always asks.
    pub fn is_running(&self) -> bool {
        !self.integration || self.session.terminal().command_running()
    }

    /// The last command submitted, as it was displayed.
    pub fn last_command(&self) -> Option<&str> {
        let (_, command) = self.last_command.as_ref()?;
        Some(command.as_str()).filter(|command| !command.is_empty())
    }

    /// What the sessions sidebar shows for this pane (ADR 0030): whether a
    /// command runs, or how the last one ended. Read from the terminal's
    /// blocks, without any file system access.
    pub fn status(&self) -> crate::sidebar::Status {
        let terminal = self.session.terminal();
        if self.integration && terminal.command_running() {
            return crate::sidebar::Status::Running;
        }
        let last = terminal
            .blocks()
            .iter()
            .rfind(|block| block.state() == woop_term::BlockState::Finished);
        match last.and_then(woop_term::Block::exit_code) {
            Some(code) if code != 0 => crate::sidebar::Status::Failed,
            _ => crate::sidebar::Status::Idle,
        }
    }

    /// How the last command that finished ended, for the editor's footer
    /// (ADR 0064): only with the integration, which reports it. Made again
    /// only when the last block changes.
    pub fn last_ended(&self) -> Option<editor::Ended> {
        if !self.integration {
            return None;
        }
        let terminal = self.session.terminal();
        let blocks = terminal.blocks();
        let key = blocks.last().map(|block| (block.id(), block.state()));
        if let Some((kept, ended)) = self.ended.borrow().as_ref()
            && *kept == key
        {
            return ended.clone();
        }
        let ended = blocks
            .iter()
            .rfind(|block| block.state() == woop_term::BlockState::Finished)
            .and_then(|last| editor::ended(last.exit_code(), last.duration()));
        *self.ended.borrow_mut() = Some((key, ended.clone()));
        ended
    }

    /// Follows what the program is doing, for a session that runs an agent.
    pub fn follow_activity(&mut self) {
        self.activity = Some(Activity::started(Instant::now()));
    }

    /// What its agent does when it rings the bell, for tests.
    #[cfg(test)]
    pub fn ask(&mut self) {
        if let Some(activity) = &mut self.activity {
            activity.bell(Instant::now());
        }
    }

    /// What the program is doing, if it is followed.
    pub fn activity(&self) -> Option<&Activity> {
        self.activity.as_ref()
    }

    /// The user has it in view.
    pub fn look(&mut self) {
        if let Some(activity) = &mut self.activity {
            activity.look(Instant::now());
        }
    }

    /// Time passed while its card may change.
    pub fn tick_activity(&mut self) {
        if let Some(activity) = &mut self.activity {
            activity.tick(Instant::now());
        }
    }

    /// The directory the shell reported, as it did: the file system is not
    /// looked at, which a network directory could hold up.
    pub fn reported_directory(&self) -> Option<std::path::PathBuf> {
        let directory = self.session.terminal().current_directory()?;
        Some(native_path(directory))
    }

    /// The last part of the directory the shell reported (ADR 0022), as
    /// written, for naming the session; the file system is not checked.
    pub fn directory_name(&self) -> Option<&str> {
        let directory = self.session.terminal().current_directory()?;
        directory
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
    }

    /// Gives the keyboard to the pane's editor, if it is active.
    pub fn focus(&self) -> Task<Message> {
        if self.editor_active() {
            editor::focus(self.id)
        } else {
            Task::none()
        }
    }

    /// Handles a message for this pane.
    pub fn update(&mut self, message: Message, history: &mut History) -> Task<Message> {
        // Clicking the grid takes the focus away from the editor; it is
        // given back so that typing keeps going to the editor.
        let clicked = message.is_click();
        let was_active = self.editor_active();
        let task = self.handle(message, history);
        self.suggest(history);
        self.after_change(task, was_active, clicked)
    }

    /// Applies output the shell produced. Called when the session reports
    /// output, also while the pane is not shown: the snapshot drawn from is
    /// then only taken once it is `shown` again, since it costs far more than
    /// a small update of the screen.
    pub fn process_output(&mut self, shown: bool, limit: std::time::Duration) -> Task<Message> {
        let was_active = self.editor_active();
        let pumped = self.session.pump_within(limit);
        let events = match pumped {
            Ok(events) => events,
            Err(error) => {
                eprintln!("woop: failed to process output: {error}");
                Vec::new()
            }
        };
        let now = Instant::now();
        // Taken also when nobody follows them, so an old one never shows up.
        let notice = self.session.terminal_mut().take_notice();
        if let Some(activity) = &mut self.activity {
            activity.output(now);
            if let Some(notice) = notice {
                activity.notice(&notice, now);
            }
        }
        for event in events {
            match event {
                TerminalEvent::Title(title) => self.title = Some(title),
                TerminalEvent::ResetTitle => self.title = None,
                TerminalEvent::Bell => {
                    if let Some(activity) = &mut self.activity {
                        activity.bell(now);
                    }
                }
                TerminalEvent::Reply(_) => {}
            }
        }
        if shown {
            self.refresh();
        } else {
            self.stale = true;
        }
        self.after_change(Task::none(), was_active, false)
    }

    /// Updates the command editor's state after the screen or the editor
    /// changed.
    fn after_change(
        &mut self,
        task: Task<Message>,
        was_active: bool,
        clicked: bool,
    ) -> Task<Message> {
        self.read_last_command();
        // Read from the terminal, not the snapshot, which a hidden pane does
        // not take.
        let terminal = self.session.terminal();
        let (awaiting, prompt) = (terminal.awaiting_command(), terminal.command_prompt());
        let turned_on = !self.keeps_editor() && self.gate.observe(awaiting, prompt);
        if turned_on {
            self.integration = true;
            self.notice = None;
            // The panel only shrinks here, never while a command starts.
            self.panel_lines = editor::lines_for(&self.editor, self.editor_room());
        }
        if !self.editor_active() {
            self.close_completion();
        }
        if self.editor_active() != was_active {
            // The rows of the prompt are drawn or not with it.
            self.above = self.read_above();
            // The grid's cursor is hidden while the editor is active.
            self.cache.clear();
        }
        // Read at each prompt, off the interface thread.
        if turned_on {
            self.branch_reads += 1;
        }
        let task = if turned_on && !self.reading_branch {
            Task::batch([task, self.start_branch_read()])
        } else {
            task
        };
        if self.editor_active() && (clicked || turned_on) {
            Task::batch([task, editor::focus(self.id)])
        } else {
            task
        }
    }

    fn handle(&mut self, message: Message, history: &mut History) -> Task<Message> {
        match message {
            Message::Key(KeyAction::Input(bytes)) => {
                self.notice = None;
                self.scroll_to_bottom();
                self.write(&bytes);
            }
            Message::Key(KeyAction::Paste) => return clipboard::read().map(Message::Pasted),
            Message::Key(KeyAction::Copy) => return self.copy_selected(),
            Message::SelectionStarted(point, kind) => {
                self.session.terminal_mut().start_selection(kind, point);
                self.refresh();
            }
            Message::SelectionExtended(point) => {
                self.session.terminal_mut().extend_selection(point);
                self.refresh();
            }
            Message::SelectBlockOutput(id) => {
                if self.session.terminal_mut().select_block_output(id) {
                    self.refresh();
                }
            }
            Message::ToggleCollapse(id) => {
                if self.session.terminal_mut().toggle_collapsed(id).is_some() {
                    self.refresh();
                }
            }
            Message::CopyBlockOutput(id) => {
                return self.copy_output(id);
            }
            // The command goes to the editor, for the user to run it. What
            // they are writing is never replaced.
            Message::EditBlockCommand(id) => {
                let command = self.session.terminal().block_command(id);
                let command = command.filter(|command| editor::holds(command));
                if let Some(command) = command
                    && self.editor_active()
                    && self.editor.is_empty()
                {
                    // The screen is for programs to write: a command that
                    // reads differently from what it is, is refused.
                    if is_plain(&command) {
                        self.set_editor_text(&command);
                    } else {
                        self.notice = Some("That command has hidden characters");
                    }
                }
            }
            Message::StripClicked => {
                if self.session.terminal_mut().jump_to_block(-1) {
                    self.refresh();
                }
            }
            Message::RunClicked => {
                self.gate.released();
                if self.editor_active() {
                    return self.editor_key(EditorKey::Submit, history);
                }
            }
            Message::PickFolder => {
                // What the user is writing is never replaced.
                if !self.editor.is_empty() {
                    self.notice = Some("Run or clear the command first");
                } else if self.editor_active() && cfg!(not(any(windows, target_os = "macos"))) {
                    self.set_editor_text("cd ");
                } else if self.editor_active() {
                    return pick_folder(self.current_directory());
                }
            }
            // The user chose the folder, so going there needs no Enter.
            Message::FolderPicked(folder) => {
                if let (Some(folder), Some(shell)) = (folder, self.shell)
                    && self.editor_active()
                    && self.editor.is_empty()
                    && let Some(command) = go_to(&folder, shell)
                {
                    self.set_editor_text(&command);
                    return self.editor_key(EditorKey::Submit, history);
                }
            }
            Message::Branch(read, branch) => {
                self.reading_branch = false;
                if read != self.branch_reads {
                    // The directory may be another one by now.
                    self.branch = None;
                    return self.start_branch_read();
                }
                if read == self.branch_reads {
                    self.branch = branch;
                }
            }
            Message::CopyBlockCommand(id) => {
                // Read now, from what is displayed, not from what the line
                // held when the command was submitted.
                if let Some(command) = self.session.terminal().block_command(id) {
                    return clipboard::write(command);
                }
            }
            Message::Key(KeyAction::JumpBlock(direction)) => {
                if self.session.terminal_mut().jump_to_block(direction) {
                    self.refresh();
                }
            }
            Message::Key(KeyAction::ScrollPages(pages)) => {
                self.scroll(pages * i32::from(self.size.rows.saturating_sub(1).max(1)));
            }
            // Handled by the window before reaching a pane.
            Message::Key(KeyAction::Workspace(_) | KeyAction::Command(_)) => {}
            Message::Scroll(lines) => self.scroll(lines),
            // A window made smaller than anything, such as a minimised one:
            // what it had is kept.
            Message::Resized(_, width) if width <= 0.0 => {}
            Message::Resized(size, width) => {
                let same = self.size == size && self.width > 0.0;
                self.width = width;
                self.panel_lines = self
                    .panel_lines
                    .max(editor::lines_for(&self.editor, self.editor_room()));
                if same {
                    return Task::none();
                }
                self.size = size;
                if let Some(activity) = &mut self.activity {
                    activity.resized(Instant::now());
                }
                if let Err(error) = self.session.resize(size) {
                    eprintln!("woop: failed to resize: {error}");
                }
                self.refresh();
            }
            Message::Pasted(Some(text)) => self.paste(text, false, history),
            // The clipboard holds no text (an image, for example): say so,
            // rather than doing nothing.
            Message::Pasted(None) => {
                if self.editor_active() {
                    self.notice = Some("The clipboard has no text to paste");
                }
            }
            Message::EditorAction(action) => {
                // A click or an input method moves away from what the list
                // completes.
                self.close_completion();
                if self.editor_active() {
                    self.edit(action, history);
                } else if let text_editor::Action::Edit(text_editor::Edit::Paste(text)) = action {
                    // Text from an input method, committed just after the
                    // editor turned off: it belongs to the shell now.
                    self.paste_into_shell(text.to_string(), false);
                }
            }
            Message::EditorPress(press) => return self.editor_press(press, history),
            Message::FocusEditor => return self.focus(),
            Message::PasteClicked => return clipboard::read().map(Message::Pasted),
            Message::Command(command) => return self.run(command),
            Message::Listed(id, entries) => return self.listed(id, &entries, history),
            Message::CompletionClicked(index) => {
                if let Some(list) = &mut self.completion {
                    list.selected = index.min(list.candidates.len().saturating_sub(1));
                }
                return self.accept_completion(history);
            }
        }
        Task::none()
    }

    /// What key presses mean right now.
    fn key_context(&self) -> keys::KeyContext {
        let terminal = self.session.terminal();
        keys::KeyContext {
            mode: terminal.mode(),
            has_selection: terminal.has_selection(),
            shortcuts: keys::Shortcuts::platform(),
            editor_active: self.editor_active(),
            bindings: Arc::clone(&self.bindings),
        }
    }

    /// Draws the pane. Only the `focused` pane takes keys.
    pub fn view<'a>(
        &'a self,
        palette: &'a Palette,
        focused: bool,
        window_focused: bool,
    ) -> Element<'a, Message> {
        let keys = self.key_context();
        // The output sits just above the editor while the screen is not
        // full, and makes room for an open completion card (ADR 0026, 0029).
        let card_rows = match &self.completion {
            Some(list) if focused => editor::card_rows(list, self.metrics),
            _ => 0,
        };
        let used = match crate::view::hidden_prompt(
            &self.screen,
            keys.editor_active && self.search.is_none(),
        ) {
            Some(row) => crate::view::used_rows_above(&self.screen, row),
            None => self.used_rows,
        };
        let shift =
            crate::view::grid_shift(self.screen.rows, used, self.panel_visible(), card_rows);
        // The cached drawing depends on the shift and on the focus (the
        // waiting prompt's bar colour, the cursor); draw again when one
        // changes.
        let lit = focused && window_focused;
        if self.drawn.get() != Some((shift, focused, lit)) {
            self.cache.clear();
            self.drawn.set(Some((shift, focused, lit)));
        }
        let grid = || TerminalView {
            screen: &self.screen,
            palette,
            metrics: self.metrics,
            keys: keys.clone(),
            takes_keys: focused,
            cursor_lit: lit,
            cache: &self.cache,
            shift,
            glyphs: &self.glyphs,
            search: self.search.as_ref(),
            above: self.above.as_ref().filter(|above| above.rows <= shift),
        };
        let tools = canvas(BlockTools(grid()))
            .width(Length::Fill)
            .height(Length::Fill);
        let grid = canvas(grid()).width(Length::Fill).height(Length::Fill);
        // Over the first rows, or the room left above them.
        let strip = self
            .strip
            .as_ref()
            .filter(|(_, command, _)| {
                self.strip_shown && !command.is_empty() && self.search.is_none()
            })
            .zip(self.screen.blocks.first())
            .map(|((_, command, place), block)| {
                crate::view::strip(command, place.as_deref(), block, palette, self.metrics)
            });
        // Only while nothing was run or printed, and nothing is written.
        let blank =
            crate::view::hidden_prompt(&self.screen, keys.editor_active && self.search.is_none())
                .is_some()
                && used == 0
                && self.screen.scroll_offset == 0
                && self.session.terminal().history_size() == 0
                && self.editor.is_empty();
        let welcome =
            blank.then(|| crate::ui::welcome(crate::ui::Style::from(palette), &self.bindings));
        let grid = stack![grid, tools].push(strip).push(welcome);

        if !self.panel_visible() {
            return grid.into();
        }
        let panel = editor::panel(editor::Panel {
            id: self.id,
            content: &self.editor,
            status: self.gate.status(self.screen.command_prompt),
            takes_keys: focused,

            lines: self.panel_lines,
            keys,
            notice: self.notice,
            palette,
            metrics: self.metrics,
            completing: self.completion.is_some(),
            colors: self
                .shell
                .map(|shell| crate::syntax::Settings::new(shell, Arc::clone(&self.specs), palette)),
            suggestion: self.drawn_suggestion().filter(|_| focused),
            branch: self
                .branch
                .as_deref()
                .map(|name| crate::glyphs::drawable_name(name, crate::ui::font())),
            directory: self
                .directory_name()
                .map(|name| crate::glyphs::drawable_name(name, crate::ui::font())),
            last: self.last_ended(),
        });
        match &self.completion {
            // Drawn over the bottom of the grid, so the grid keeps its size.
            Some(list) if focused => {
                // A card that floats just above the editor, lined up with its
                // text (ADR 0027).
                let list = container(editor::completion_list(list, palette, self.metrics))
                    .height(Length::Fill)
                    .align_bottom(Length::Fill)
                    .padding(iced::Padding {
                        // Where the editor's text starts: the bar, the marker
                        // and the editor's padding, less the card's own edge.
                        left: 12.0 + editor::mark_width(self.metrics),
                        right: 8.0 * self.metrics.cell_width,
                        bottom: 4.0,
                        top: 0.0,
                    });
                column![stack![grid, list], panel].into()
            }
            _ => column![grid, panel].into(),
        }
    }

    /// The room the editor has for text.
    fn editor_room(&self) -> editor::Room {
        editor::Room::new(self.width, self.size.cols, self.metrics)
    }

    /// Output switched to the other screen while the user writes: nothing
    /// runs, so the editor keeps the keys until they act.
    fn keeps_editor(&self) -> bool {
        let terminal = self.session.terminal();
        self.editor_active()
            && !self.editor.is_empty()
            && terminal.mode().alt_screen
            && terminal.prompted()
            && !terminal.command_running()
    }

    /// The editor takes the keys ([`Gate`]).
    fn editor_active(&self) -> bool {
        self.gate.is_active()
    }

    /// The editor's panel is shown once the shell reported a prompt, except
    /// while a full-screen application uses the pane.
    fn panel_visible(&self) -> bool {
        self.integration && (!self.session.terminal().mode().alt_screen || self.editor_active())
    }

    /// Applies an editing action to the editor's text.
    fn edit(&mut self, action: text_editor::Action, history: &mut History) {
        if action.is_edit() {
            self.text_changed(history);
        }
        self.editor.perform(action);
        self.grow_panel();
    }

    /// Replaces the editor's text, with the cursor at its end. A pending
    /// confirmation no longer applies; a walk through the history goes on.
    fn set_editor_text(&mut self, text: &str) {
        self.close_completion();
        self.gate.edited();
        self.notice = None;
        self.editor = Content::with_text(text);
        self.editor
            .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
        self.grow_panel();
    }

    /// The editor's text changed: a walk through the history, a pending
    /// confirmation and a notice no longer apply.
    fn text_changed(&mut self, history: &mut History) {
        history.stop_walking();
        self.gate.edited();
        self.notice = None;
        // What the list completes changed (a paste, for example).
        self.close_completion();
    }

    /// The panel grows with the text; it shrinks only at a new prompt, so
    /// the grid is not resized while editing or when a command starts.
    /// Once the editor is empty again, the panel goes back to one line.
    fn grow_panel(&mut self) {
        self.panel_lines = if self.editor.is_empty() {
            1
        } else {
            self.panel_lines
                .max(editor::lines_for(&self.editor, self.editor_room()))
        };
    }

    /// The terminal's mode, as far as it can be believed. At the prompt of
    /// PowerShell, which never asks to be told what is pasted, something it
    /// printed did: told all the same, it would put the lines one above the
    /// other and run them backwards (ADR 0050).
    fn mode(&self) -> woop_term::TerminalMode {
        let terminal = self.session.terminal();
        let mut mode = terminal.mode();
        let at_prompt = terminal.prompted() && !terminal.command_running();
        let never = self.shell == Some(Shell::PowerShell) || !terminal.prompt_takes_pastes();
        if at_prompt && never {
            mode.bracketed_paste = false;
        }
        mode
    }

    /// Whether pasting `text` could run it: it has line breaks, and nothing
    /// says that the program tells a paste from keys. `cmd.exe` never does,
    /// and does not say when a program of its own runs, so it counts for
    /// nothing there.
    fn may_run(&self, text: &str) -> bool {
        let mut mode = self.mode();
        mode.bracketed_paste &= !self.is_cmd;
        input::runs_when_pasted(text, mode)
    }

    /// Says something until a key is typed.
    pub fn tell(&mut self, notice: &'static str) {
        self.notice = Some(notice);
    }

    /// Keeps about `lines` of scrollback.
    pub fn keep_history(&mut self, lines: usize) {
        if std::mem::replace(&mut self.history_lines, lines) == lines {
            return;
        }
        self.session.terminal_mut().set_history_lines(lines);
        self.stale = true;
    }

    /// Enter was released: the next one is another.
    pub fn enter_released(&mut self) {
        self.gate.released();
    }

    /// Whether it has the size it is drawn with.
    pub fn is_laid_out(&self) -> bool {
        self.width > 0.0
    }

    /// The program the session was started with.
    pub fn runs(&mut self, program: &str) {
        let name = program.rsplit(['\\', '/']).next().unwrap_or_default();
        let name = name.to_ascii_lowercase();
        self.is_cmd = matches!(name.as_str(), "cmd" | "cmd.exe");
    }

    /// Pastes text into the shell, as on the grid, or leaves it to be asked
    /// about if it could run. Returns whether it was sent.
    fn paste_into_shell(&mut self, text: String, confirmed: bool) -> bool {
        if text.len() > woop_term::MAX_PENDING_INPUT {
            self.notice = Some("That is too much to paste at once");
            return false;
        }
        if !confirmed && self.may_run(&text) {
            self.to_ask = Some(text);
            return false;
        }
        let bytes = input::encode_paste(&text, self.mode());
        self.scroll_to_bottom();
        let sent = self.write(&bytes);
        if !sent {
            self.notice = Some("That could not be pasted");
        }
        sent
    }

    /// Text that was pasted and that the user is to be asked about.
    pub fn take_question(&mut self) -> Option<String> {
        self.to_ask.take()
    }

    /// The user was asked about `text` and wants it pasted.
    pub fn paste_confirmed(&mut self, text: String, history: &mut History) -> Task<Message> {
        let was_active = self.editor_active();
        self.paste(text, true, history);
        self.suggest(history);
        self.after_change(Task::none(), was_active, false)
    }

    fn paste(&mut self, text: String, confirmed: bool, history: &mut History) {
        if self.editor_active() {
            self.paste_into_editor(text, confirmed, history);
        } else {
            self.paste_into_shell(text, confirmed);
        }
    }

    /// Pastes text into the editor, within the editor's limits: laying out
    /// very long text makes every key slow. Larger text goes to the shell's
    /// own line as a paste when the editor is empty, and is refused
    /// otherwise. Control characters are kept here and removed when the
    /// command is sent.
    fn paste_into_editor(&mut self, text: String, confirmed: bool, history: &mut History) {
        if editor::fits(&self.editor, &text) {
            self.edit(
                text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(text))),
                history,
            );
        } else if self.editor.is_empty() {
            if self.paste_into_shell(text, confirmed) {
                self.gate.consume(Consumed::HandedOff);
            }
        } else {
            self.notice =
                Some("Too long to edit here: clear the editor to paste it into the shell");
        }
    }

    /// Handles a key pressed in the editor, with the state at this moment.
    fn editor_press(
        &mut self,
        mut press: text_editor::KeyPress,
        history: &mut History,
    ) -> Task<Message> {
        let keys = self.key_context();
        if !self.editor_active() {
            // Pressed just after the editor turned off (after Enter, before
            // the window was redrawn): the key goes to the shell as on the
            // grid, in order with the ones after it.
            let grid = keys::KeyContext {
                editor_active: false,
                ..keys.clone()
            };
            return match keys::key_press(&press.key, press.modifiers, press.text.as_deref(), &grid)
            {
                Some(action) => self.handle(Message::Key(action), history),
                None => Task::none(),
            };
        }
        // Keys reach the editor even when a click elsewhere took its focus;
        // the focus is given back so its cursor shows again.
        let refocus = !matches!(press.status, text_editor::Status::Focused { .. });
        press.status = text_editor::Status::Focused { is_hovered: false };

        if self.take_suggestion(&press, history) {
            return if refocus {
                editor::focus(self.id)
            } else {
                Task::none()
            };
        }
        let context = editor::context(
            &self.editor,
            Some(self.editor_room()),
            keys,
            self.completion.is_some(),
        );
        let key = keys::editor_key(&press.key, press.modifiers, press.text.as_deref(), context);
        if !matches!(
            key,
            EditorKey::CompletionMove(_) | EditorKey::CompletionEnter | EditorKey::CompletionClose
        ) {
            // Any other key closes the list and acts as usual.
            self.close_completion();
        }
        let task = match key {
            EditorKey::Edit => match text_editor::Binding::from_key_press(press) {
                Some(binding) => self.apply_binding(binding, history),
                None => Task::none(),
            },
            key => self.editor_key(key, history),
        };
        if refocus {
            Task::batch([task, editor::focus(self.id)])
        } else {
            task
        }
    }

    /// Performs one of the editor's own key bindings.
    fn apply_binding(
        &mut self,
        binding: text_editor::Binding<Message>,
        history: &mut History,
    ) -> Task<Message> {
        use text_editor::{Action, Binding, Edit};
        match binding {
            Binding::Copy => return self.copy_editor_selection(),
            Binding::Cut => {
                let task = self.copy_editor_selection();
                if self.editor.selection().is_some() {
                    self.edit(Action::Edit(Edit::Delete), history);
                }
                return task;
            }
            Binding::Paste => return clipboard::read().map(Message::Pasted),
            Binding::Move(motion) => self.edit(Action::Move(motion), history),
            Binding::Select(motion) => self.edit(Action::Select(motion), history),
            Binding::SelectWord => self.edit(Action::SelectWord, history),
            Binding::SelectLine => self.edit(Action::SelectLine, history),
            Binding::SelectAll => self.edit(Action::SelectAll, history),
            Binding::Insert(ch) => self.edit(Action::Edit(Edit::Insert(ch)), history),
            Binding::Enter => self.edit(Action::Edit(Edit::Enter), history),
            Binding::Backspace => self.edit(Action::Edit(Edit::Backspace), history),
            Binding::Delete => self.edit(Action::Edit(Edit::Delete), history),
            Binding::Sequence(bindings) => {
                return Task::batch(
                    bindings
                        .into_iter()
                        .map(|binding| self.apply_binding(binding, history))
                        .collect::<Vec<_>>(),
                );
            }
            // The editor keeps the focus while it is active; Woop produces
            // no custom bindings.
            Binding::Unfocus | Binding::Custom(_) => {}
        }
        Task::none()
    }

    fn copy_editor_selection(&self) -> Task<Message> {
        self.editor
            .selection()
            .map_or_else(Task::none, clipboard::write)
    }

    fn editor_key(&mut self, key: EditorKey, history: &mut History) -> Task<Message> {
        let mode = self.mode();
        match key {
            EditorKey::Submit => {
                // Output may have moved the cursor since the editor turned
                // on; if the shell's line might hold text, the user confirms.
                if self.gate.submit(self.session.terminal().awaiting_command())
                    == gate::Submit::Confirm
                {
                    return Task::none();
                }
                let text = self.editor.text();
                self.scroll_to_bottom();
                // If the input cannot be queued, the text stays in the
                // editor, so nothing typed is lost.
                if self.write(&input::encode_command(&text, mode)) {
                    history.push(&text);
                    self.gate.consume(Consumed::Submitted);
                    self.close_completion();
                    self.editor = Content::new();
                    self.notice = None;
                }
            }
            EditorKey::HandOff(key) => {
                let text = self.editor.text();
                // A line break would run part of the command, so multi-line
                // text is not handed off.
                if let Some(mut bytes) = input::encode_text_for_line(&text, mode) {
                    bytes.extend_from_slice(&key);
                    self.scroll_to_bottom();
                    if self.write(&bytes) {
                        history.stop_walking();
                        self.gate.consume(Consumed::HandedOff);
                        self.close_completion();
                        self.editor = Content::new();
                        self.notice = None;
                    }
                }
            }
            EditorKey::HistoryPrevious => {
                let current = self.editor.text();
                if let Some(command) = history.previous(&current, self.shell).map(str::to_owned) {
                    self.set_editor_text(&command);
                }
            }
            EditorKey::HistoryNext => {
                if let Some(command) = history.next(self.shell).map(str::to_owned) {
                    self.set_editor_text(&command);
                }
            }
            EditorKey::Complete => return self.complete(history),
            EditorKey::CompletionMove(step) => {
                if let Some(list) = &mut self.completion {
                    list.select(step);
                }
            }
            EditorKey::CompletionEnter => {
                if self
                    .completion
                    .as_ref()
                    .is_some_and(completion::List::enter_runs)
                {
                    self.close_completion();
                    return self.editor_key(EditorKey::Submit, history);
                }
                return self.accept_completion(history);
            }
            EditorKey::CompletionClose => self.close_completion(),
            EditorKey::Clear => {
                history.stop_walking();
                self.set_editor_text("");
            }
            EditorKey::Shell(bytes) => {
                self.write(&bytes);
            }
            EditorKey::CopyGrid => return self.copy_selected(),
            EditorKey::Copy => return self.copy_editor_selection(),
            EditorKey::Paste => return clipboard::read().map(Message::Pasted),
            EditorKey::Newline => {
                self.edit(text_editor::Action::Edit(text_editor::Edit::Enter), history);
            }
            EditorKey::Type(ch) => {
                self.edit(
                    text_editor::Action::Edit(text_editor::Edit::Insert(ch)),
                    history,
                );
            }
            // Edit is resolved by the caller; Ignore does nothing.
            EditorKey::Edit | EditorKey::Ignore => {}
        }
        Task::none()
    }

    /// Closes the completion list and forgets a completion waiting for its
    /// listing.
    pub fn close_completion(&mut self) {
        self.completion = None;
        self.pending = None;
    }

    /// Completes the word or command at the cursor (ADR 0023): paths from
    /// a listing read off the interface thread, and commands from the
    /// history.
    fn complete(&mut self, history: &mut History) -> Task<Message> {
        self.close_completion();
        let Some(shell) = self.shell else {
            return self.hand_off_tab(history);
        };
        let text = self.editor.text();
        let cursor = self.editor.cursor();
        let position = cursor.position;
        let line = self
            .editor
            .line(position.line)
            .map(|line| line.text.into_owned())
            .unwrap_or_default();
        let at_end = position.line + 1 >= self.editor.line_count() && position.column >= line.len();
        let commands = if at_end && cursor.selection.is_none() && !text.trim().is_empty() {
            completion::history_candidates(&text, history.newest_first(Some(shell)))
        } else {
            Vec::new()
        };
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let words = completion::words_at(&lines, position.line, position.column, shell);
        let start = completion::command_start(&words, shell);
        let mut path = completion::PathRequest {
            line: position.line,
            // The one that is matched: a quote opened above may end in this
            // line.
            word: words
                .last()
                .cloned()
                .unwrap_or_else(|| completion::word_before(&line, position.column, shell)),
            cursor: position.column,
            shell,
            ignore_case: cfg!(windows) || cfg!(target_os = "macos"),
            separator: if shell == Shell::PowerShell && cfg!(windows) {
                '\\'
            } else {
                '/'
            },
        };
        // Inside a quote opened above, or one Woop may not see, quoting for
        // the word alone would protect nothing: the shell completes it
        // instead.
        let free = cursor.selection.is_none()
            && !completion::quoted_from_above(&lines, position.line, position.column, shell)
            && !completion::hard_to_quote(&lines, position.line, position.column, shell);
        // An argument of a command with a specification (ADR 0024);
        // otherwise a path, except for the command itself.
        let spec = (free && words.len() >= start + 2)
            .then(|| self.specs.find(&words[start].value, cfg!(windows)))
            .flatten();
        let (known, lookup) = match spec {
            Some(spec) => {
                let suggestion = specs::suggest(spec, &words, &path);
                path = suggestion.request.unwrap_or(path);
                (suggestion.candidates, suggestion.lookup)
            }
            None if free && completes_paths(&line, &path) => (Vec::new(), Some(Arg::Path)),
            None => (Vec::new(), None),
        };
        let Some((job, want)) = lookup.and_then(|arg| self.lookup_for(&arg, &path)) else {
            return self.offer(known, commands, &path, false, history);
        };
        if self.listing {
            // The last listing has not returned (a slow or hung file
            // system): the shell's own completion is tried instead.
            return self.hand_off_tab(history);
        }
        self.listing = true;
        self.requests += 1;
        let id = self.requests;
        self.pending = Some(Pending {
            id,
            text,
            cursor: position,
            path,
            known,
            want,
            history: commands,
            asked: std::time::Instant::now(),
        });
        Task::perform(lookup_off_thread(job), move |entries| {
            Message::Listed(id, entries)
        })
    }

    /// What to read, off the interface thread, for an argument of kind
    /// `arg`; `None` when it cannot be known (no reported directory).
    fn lookup_for(&self, arg: &Arg, path: &completion::PathRequest) -> Option<(Lookup, Want)> {
        // bash, zsh and fish on Windows speak in `/c/Users` paths, which
        // Windows does not understand.
        let msys = cfg!(windows) && path.shell != Shell::PowerShell;
        let native = |text: &str| {
            msys.then(|| completion::msys_to_native(text))
                .flatten()
                .unwrap_or_else(|| text.to_owned())
        };
        let cwd = self
            .session
            .terminal()
            .current_directory()
            .map(|cwd| std::path::PathBuf::from(native(cwd)))
            .filter(|cwd| cwd.is_absolute());
        let git = |names| Some((Lookup::Git(cwd.clone()?, names), Want::Names));
        match arg {
            Arg::Path | Arg::File | Arg::Directory => {
                let (dir, prefix) = completion::split_path(&path.word.value, path.shell);
                let prefix = prefix.to_owned();
                let dir = native(dir);
                let directory = completion::directory_to_list(
                    &dir,
                    path.word.tilde,
                    cwd.as_deref(),
                    home_directory().as_deref(),
                    path.shell,
                )?;
                let only_directories = *arg == Arg::Directory;
                Some((
                    Lookup::Directory(directory, prefix, path.ignore_case),
                    Want::Paths { only_directories },
                ))
            }
            Arg::GitBranch => git(lookup::GitNames::Branches),
            Arg::GitTag => git(lookup::GitNames::Tags),
            Arg::GitRef => git(lookup::GitNames::Refs),
            Arg::GitRemote => git(lookup::GitNames::Remotes),
            Arg::SshHost => Some((Lookup::SshHosts(home_directory()?), Want::Names)),
            Arg::Text | Arg::Values(_) => None,
        }
    }

    /// A listing arrived: offers its completions if the editor still holds
    /// what it held when Tab was pressed.
    fn listed(
        &mut self,
        id: u64,
        entries: &[completion::Entry],
        history: &mut History,
    ) -> Task<Message> {
        // Only one listing runs at a time, so this is the one.
        self.listing = false;
        let current = self.pending.as_ref().is_some_and(|pending| {
            pending.id == id
                && self.editor_active()
                && self.editor.cursor().position == pending.cursor
                && self.editor.cursor().selection.is_none()
                && self.editor.text() == pending.text
        });
        let Some(pending) = self.pending.take().filter(|_| current) else {
            return Task::none();
        };
        let found = match pending.want {
            Want::Paths { only_directories } => {
                let mut paths = completion::path_candidates(&pending.path, entries);
                if only_directories {
                    paths.retain(|candidate| candidate.kind == completion::Kind::Directory);
                }
                paths
            }
            Want::Names => completion::word_candidates(
                &pending.path,
                entries.iter().map(|entry| entry.name.as_str()),
                completion::Kind::Value,
            ),
        };
        let mut candidates = pending.known;
        candidates.extend(found);
        // The user may have moved on, about to press Enter: a late result
        // opens the list instead of changing the line.
        let late = pending.asked.elapsed() > LATE_LISTING;
        self.offer(candidates, pending.history, &pending.path, late, history)
    }

    /// Does what [`completion::decide`] says: inserts the only completion,
    /// opens the list, or hands the text to the shell's own completion.
    fn offer(
        &mut self,
        words: Vec<completion::Candidate>,
        commands: Vec<completion::Candidate>,
        path: &completion::PathRequest,
        late: bool,
        history: &mut History,
    ) -> Task<Message> {
        match completion::decide(words, commands, path, late) {
            completion::Decision::HandOff => return self.hand_off_tab(history),
            completion::Decision::Nothing => {
                self.notice = Some("Nothing to complete");
            }
            completion::Decision::Insert(candidate) => self.apply(&candidate, history),
            completion::Decision::Open { insert, list } => {
                if let Some(common) = insert {
                    self.apply(&common, history);
                }
                self.completion = Some(list);
            }
        }
        Task::none()
    }

    /// Inserts the chosen completion and closes the list.
    fn accept_completion(&mut self, history: &mut History) -> Task<Message> {
        let chosen = self
            .completion
            .take()
            .and_then(|list| list.chosen().cloned());
        if let Some(candidate) = chosen {
            self.apply(&candidate, history);
        }
        Task::none()
    }

    /// Replaces the part of the editor's text a completion is for.
    fn apply(&mut self, candidate: &completion::Candidate, history: &mut History) {
        match candidate.span {
            completion::Span::All => {
                history.stop_walking();
                self.set_editor_text(&candidate.text);
            }
            completion::Span::Word { line, start, end } => {
                let replaced = end.saturating_sub(start);
                if !editor::fits(&self.editor, &candidate.text) && candidate.text.len() > replaced {
                    self.notice = Some("Too long to insert into the editor");
                    return;
                }
                self.text_changed(history);
                editor::replace(&mut self.editor, line, start, end, &candidate.text);
                self.grow_panel();
            }
        }
    }

    /// Hands the editor's text and a Tab to the shell's own completion.
    fn hand_off_tab(&mut self, history: &mut History) -> Task<Message> {
        let mode = self.session.terminal().mode();
        match input::encode_key(input::Key::Tab, input::Modifiers::default(), mode) {
            Some(bytes) => self.editor_key(EditorKey::HandOff(bytes), history),
            None => Task::none(),
        }
    }

    /// Runs a command from the command palette.
    fn run(&mut self, command: PaneCommand) -> Task<Message> {
        let last = self
            .session
            .terminal()
            .blocks()
            .iter()
            .rfind(|block| block.state() == woop_term::BlockState::Finished)
            .map(woop_term::Block::id);
        match (command, last) {
            (PaneCommand::ScrollToBottom, _) => self.scroll_to_bottom(),
            (PaneCommand::CopyLastCommand, Some(id)) => {
                // Read from what is displayed, as when copying from the bar.
                if let Some(command) = self.session.terminal().block_command(id) {
                    return clipboard::write(command);
                }
            }
            (PaneCommand::CopyLastOutput, Some(id)) => {
                return self.copy_output(id);
            }
            (PaneCommand::ToggleLastOutput, Some(id)) => {
                if self.session.terminal_mut().toggle_collapsed(id).is_some() {
                    self.refresh();
                }
            }
            // No command has finished yet.
            (_, None) => {
                self.notice = Some(if self.integration {
                    "No command has finished in this pane yet"
                } else {
                    "This needs the integration with the shell, which this pane does not have"
                });
            }
        }
        Task::none()
    }

    /// The text that would be copied: what is selected in the grid, or else
    /// in the editor.
    pub fn text_to_copy(&self) -> Option<String> {
        let grid = self.session.terminal().selection_text();
        grid.or_else(|| self.editor.selection())
    }

    /// What there is to tell, if the panel that tells it is not shown.
    pub fn hidden_notice(&self) -> Option<&'static str> {
        self.notice.filter(|_| !self.panel_visible())
    }

    /// Whether the completion list is open.
    #[cfg(test)]
    pub fn is_completing(&self) -> bool {
        self.completion.is_some()
    }

    #[cfg(test)]
    pub fn edit_for_tests(&mut self, action: text_editor::Action) {
        self.edit(action, &mut History::default());
    }

    #[cfg(test)]
    pub fn open_list_for_tests(&mut self) {
        self.completion = Some(completion::List::default());
    }

    #[cfg(test)]
    pub fn written_for_tests(&self) -> &[Vec<u8>] {
        &self.written
    }

    #[cfg(test)]
    pub fn advance_for_tests(&mut self, output: &[u8]) {
        self.session.terminal_mut().advance(output);
    }

    #[cfg(test)]
    pub fn shell_for_tests(&mut self, shell: Shell) {
        self.prompt_for_tests(b"A");
        self.integration = true;
        self.shell = Some(shell);
    }

    #[cfg(test)]
    pub fn turn_editor_on_for_tests(&mut self) {
        self.gate.observe(Some(1), Some(1));
    }

    #[cfg(test)]
    pub fn text_for_tests(&self) -> String {
        self.editor.text()
    }

    #[cfg(test)]
    pub fn submit_for_tests(&mut self, text: &str, history: &mut History) {
        self.set_editor_text(text);
        self.turn_editor_on_for_tests();
        // Asked to confirm, since no prompt is on the screen.
        drop(self.editor_key(EditorKey::Submit, history));
        self.gate.released();
        drop(self.editor_key(EditorKey::Submit, history));
    }

    /// A prompt mark, as the shell's integration prints it.
    #[cfg(test)]
    pub fn prompt_for_tests(&mut self, mark: &[u8]) {
        let token = woop_term::shell_integration::MarkToken::generate();
        let terminal = self.session.terminal_mut();
        terminal.require_mark_token(&token);
        let kind = String::from_utf8_lossy(mark);
        terminal.advance(format!("\x1b]133;{kind};woop={}\x07", token.as_str()).as_bytes());
    }

    #[cfg(test)]
    pub fn forget_integration_for_tests(&mut self) {
        self.integration = false;
    }

    #[cfg(test)]
    pub fn writes_for_tests(&self) -> bool {
        self.editor_active()
    }

    #[cfg(test)]
    pub fn clear_for_tests(&mut self) {
        self.set_editor_text("");
    }

    #[cfg(test)]
    pub fn rows_above_for_tests(&self) -> usize {
        self.above.as_ref().map_or(0, |above| above.rows)
    }

    /// What follows a change of the screen, without reading what the real
    /// shell prints, which comes whenever it does.
    #[cfg(test)]
    pub fn observe_for_tests(&mut self) {
        let was_active = self.editor_active();
        self.refresh();
        drop(self.after_change(Task::none(), was_active, false));
    }

    #[cfg(test)]
    pub fn history_for_tests(&self) -> usize {
        self.history_lines
    }

    #[cfg(test)]
    pub fn press_enter_for_tests(&mut self, history: &mut History) -> Task<Message> {
        self.editor_key(EditorKey::Submit, history)
    }

    #[cfg(test)]
    pub fn complete_for_tests(&mut self, text: &str) {
        self.set_editor_text(text);
        drop(self.complete(&mut History::default()));
    }

    /// Copies the output of block `id`. Selected only to read it: left so,
    /// the next Ctrl+C would copy it again instead of interrupting.
    fn copy_output(&mut self, id: u64) -> Task<Message> {
        if !self.session.terminal_mut().select_block_output(id) {
            return Task::none();
        }
        let task = self.copy_selected();
        self.refresh();
        self.notice = Some("The output was copied");
        task
    }

    fn copy_selected(&mut self) -> Task<Message> {
        let Some(text) = self.text_to_copy() else {
            return Task::none();
        };
        // The selection of the grid is cleared once copied, so that a second
        // Ctrl+C on Windows interrupts the shell as usual.
        if self.session.terminal().has_selection() {
            self.session.terminal_mut().clear_selection();
            self.refresh();
        }
        clipboard::write(text)
    }

    fn scroll(&mut self, lines: i32) {
        let terminal = self.session.terminal();
        if terminal.mode().alt_screen {
            // Full-screen applications have no history; send arrow keys so
            // they can scroll their own content.
            let key = if lines > 0 {
                input::Key::Up
            } else {
                input::Key::Down
            };
            if let Some(bytes) =
                input::encode_key(key, input::Modifiers::default(), terminal.mode())
            {
                self.write(&bytes.repeat(lines.unsigned_abs() as usize));
            }
        } else {
            // The output sits lower by the rows of the hidden prompt, so as
            // many steps would move nothing.
            let low = self.low_rows();
            let terminal = self.session.terminal_mut();
            let before = terminal.scroll_offset();
            let skip = if before == 0 && lines > 0 { low } else { 0 };
            terminal.scroll(lines + skip);
            if lines < 0 && terminal.scroll_offset() <= usize::try_from(low).unwrap_or(0) {
                terminal.scroll_to_bottom();
            }
            self.refresh();
        }
    }

    /// Brings the view back to the most recent output, as typing does.
    fn scroll_to_bottom(&mut self) {
        if self.session.terminal().scroll_offset() > 0 {
            self.session.terminal_mut().scroll_to_bottom();
            self.refresh();
        }
    }

    /// Queues input for the shell. Returns whether it was accepted.
    fn write(&mut self, bytes: &[u8]) -> bool {
        #[cfg(test)]
        self.written.push(bytes.to_vec());
        if let Some(activity) = &mut self.activity {
            activity.input(Instant::now());
        }
        match self.session.write(bytes) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("woop: failed to send input: {error}");
                false
            }
        }
    }

    /// The editor's only line, if the cursor is at its end and nothing is
    /// selected: where a suggestion may follow.
    fn suggestible(&self) -> Option<String> {
        let cursor = self.editor.cursor();
        if !self.editor_active() || cursor.selection.is_some() || self.editor.line_count() != 1 {
            return None;
        }
        let line = self.editor.line(0)?.text.into_owned();
        (cursor.position.column == line.len()).then_some(line)
    }

    /// Looks for what to suggest, if the line changed since the last time.
    fn suggest(&mut self, history: &History) {
        let line = self.suggestible();
        if self.suggested_for == line {
            return;
        }
        self.suggestion = match (&line, self.shell) {
            (Some(line), Some(shell)) => {
                crate::syntax::suggestion(line, history, shell, &self.specs)
            }
            _ => None,
        };
        self.suggested_for = line;
    }

    /// Takes the suggestion, or its first word, if `press` asks for it.
    fn take_suggestion(&mut self, press: &text_editor::KeyPress, history: &mut History) -> bool {
        use iced::keyboard::{Key, key::Named};
        let modifiers = press.modifiers;
        let word = if modifiers.is_empty() {
            false
        } else if modifiers == keys::word_modifier() {
            true
        } else {
            return false;
        };
        if press.key != Key::Named(Named::ArrowRight)
            || self.completion.is_some()
            || self.drawn_suggestion().is_none()
        {
            return false;
        }
        let Some(rest) = self.suggestion.clone() else {
            return false;
        };
        let taken = if word {
            crate::syntax::first_word(&rest)
        } else {
            &rest
        };
        let paste = text_editor::Edit::Paste(Arc::new(taken.to_owned()));
        self.edit(text_editor::Action::Edit(paste), history);
        true
    }

    /// The suggestion as it may be drawn after the line: if there is room
    /// for all of it, and only with characters one cell wide.
    fn drawn_suggestion(&self) -> Option<(usize, String)> {
        let rest = self.suggestion.as_deref()?;
        let line = self.suggested_for.as_deref()?;
        if self.completion.is_some() || self.suggestible().as_deref() != Some(line) {
            return None;
        }
        let narrow = |ch: char| ch < '\u{300}' && !ch.is_control() && ch != '\u{ad}';
        let used = line.chars().count();
        // The panel is a little narrower than the grid.
        let room = usize::from(self.size.cols).saturating_sub(used + 4);
        if !line.chars().all(narrow) || !rest.chars().all(narrow) {
            return None;
        }
        // All of it or nothing: what is taken is what was shown.
        (rest.chars().count() <= room).then(|| (used, rest.to_owned()))
    }

    /// Reads the command of the last block submitted, once for each.
    fn read_last_command(&mut self) {
        let terminal = self.session.terminal();
        let submitted = |block: &&woop_term::Block| block.state() != woop_term::BlockState::Prompt;
        let Some(block) = terminal.blocks().iter().rfind(submitted) else {
            return;
        };
        let known = self.last_command.as_ref().map(|(known, _)| *known);
        if known != Some(block.id()) {
            self.last_command = Some((block.id(), block.title().to_owned()));
        }
    }

    /// How many rows lower the output sits, at the bottom of the scrollback,
    /// than the screen says: those of the prompt that is not drawn.
    fn low_rows(&self) -> i32 {
        let active = self.editor_active() && self.search.is_none() && self.panel_visible();
        let Some(prompt) = crate::view::hidden_prompt(&self.screen, active) else {
            return 0;
        };
        let used = crate::view::used_rows_above(&self.screen, prompt);
        let low = self.screen.rows.saturating_sub(used);
        i32::try_from(low.min(self.session.terminal().history_size())).unwrap_or(0)
    }

    /// The rows of the history that fill those of a prompt that is not
    /// drawn, if the screen is otherwise full: after it was cleared, nothing
    /// may come back.
    fn read_above(&self) -> Option<Screen> {
        /// Most rows of a prompt and the blank ones before it.
        const MOST: usize = 4;
        let rows = usize::try_from(self.low_rows()).ok()?;
        if rows == 0 || rows > MOST || rows >= self.screen.rows {
            return None;
        }
        self.session.terminal().rows_above(rows)
    }

    /// Reads the branch of the directory the shell is in now.
    fn start_branch_read(&mut self) -> Task<Message> {
        self.reading_branch = true;
        let read = self.branch_reads;
        let directory = self.session.terminal().current_directory();
        let reading = read_branch(directory.map(native_path));
        Task::perform(reading, move |branch| Message::Branch(read, branch))
    }

    /// Looks for `text` in what the pane shows and kept, going to the
    /// previous (negative) or next match; nothing is marked without it.
    pub fn search(&mut self, text: &str, direction: i32) -> Found {
        self.search = Query::new(text);
        let terminal = self.session.terminal_mut();
        let found = match &self.search {
            Some(query) => terminal.find(query, direction),
            None => {
                terminal.clear_selection();
                Found::default()
            }
        };
        self.refresh();
        found
    }

    /// Looks for other text, from the latest output.
    pub fn search_again(&mut self, text: &str) -> Found {
        self.session.terminal_mut().clear_selection();
        self.search(text, -1)
    }

    /// Nothing is searched any more; the match found stays selected.
    pub fn end_search(&mut self) {
        self.search = None;
        self.refresh();
    }

    /// Copies what is selected.
    pub fn copy_selection(&self) -> Task<crate::Message> {
        self.session
            .terminal()
            .selection_text()
            .map_or_else(Task::none, clipboard::write)
    }

    /// Goes to the previous (negative) or next command that failed.
    pub fn jump_to_failed(&mut self, direction: i32) {
        if self.session.terminal_mut().jump_to_failed(direction) {
            self.refresh();
        }
    }

    /// The list of the commands run here (ADR 0042).
    pub fn block_list(&self, id: PaneId) -> crate::blocklist::BlockList {
        let blocks = self.session.terminal().blocks();
        crate::blocklist::BlockList::new(id, blocks, self.metrics.font)
    }

    /// Goes to the command of block `id`.
    pub fn go_to_block(&mut self, id: u64) {
        if self.session.terminal_mut().go_to_block(id) {
            self.refresh();
        }
    }

    /// The command of the first block in view, if its prompt is above. Its
    /// text is read once for each block.
    fn read_strip(&mut self) {
        let above = self
            .screen
            .blocks
            .first()
            .filter(|block| block.prompt_row.is_none() && block.rows.start == 0)
            .map(|block| block.id);
        // Kept while it is not shown: output decides when that is, and
        // reading it again each time would be for output to repeat.
        self.strip_shown = above.is_some();
        let Some(id) = above else {
            return;
        };
        if self.strip.as_ref().is_some_and(|(known, ..)| *known == id) {
            return;
        }
        // Of the block, not of the screen, which programs write over; drawn
        // within the budget for symbols (ADR 0034).
        let blocks = self.session.terminal().blocks();
        let (title, place) = match blocks.binary_search_by_key(&id, woop_term::Block::id) {
            Ok(index) => (blocks[index].title(), blocks[index].place()),
            Err(_) => ("", None),
        };
        let text = crate::glyphs::drawable_text(title, self.metrics.font);
        let place = place.map(|place| crate::glyphs::drawable_name(place, crate::ui::font()));
        self.strip = Some((id, text, place));
    }

    fn refresh(&mut self) {
        self.stale = false;
        self.session.terminal().screen_into(&mut self.screen);
        self.used_rows = crate::view::used_rows(&self.screen);
        self.above = self.read_above();
        self.read_strip();
        self.glyphs.step(&self.screen, self.metrics.font);
        self.cache.clear();
    }
}

/// Whether the word before the cursor is completed as a path. A first word
/// without a separator names a command, which the shell completes better.
fn completes_paths(line: &str, path: &completion::PathRequest) -> bool {
    let value = &path.word.value;
    let before = line.get(..path.word.start).unwrap_or_default().trim_end();
    let command_position = before.is_empty() || before.ends_with([';', '|', '&', '(']);
    !command_position
        || path.word.tilde
        || value.starts_with('.')
        || value.contains(|ch| ch == '/' || (ch == '\\' && path.shell == Shell::PowerShell))
}

/// Whether a command read from the screen is what it looks like.
fn is_plain(command: &str) -> bool {
    let hidden = |ch: char| {
        ch == '\u{a0}' || ch != '\n' && (ch.is_control() || completion::is_deceptive(ch))
    };
    !command.chars().any(hidden)
}

/// A directory as the shell reported it. Git Bash writes Windows drives as
/// `/c/Users`.
fn native_path(reported: &str) -> std::path::PathBuf {
    let converted = cfg!(windows).then(|| completion::msys_to_native(reported));
    match converted.flatten() {
        Some(path) => path.into(),
        None => reported.into(),
    }
}

/// Whether `directory` is there, as far as can be told in a short time: it
/// may be on a drive that does not answer.
fn answers(directory: &std::path::Path) -> bool {
    const LIMIT: std::time::Duration = std::time::Duration::from_millis(500);
    let directory = directory.to_owned();
    crate::bounded::within(&crate::bounded::DIRECTORIES, LIMIT, move || {
        directory.is_dir()
    })
    .unwrap_or(false)
}

/// Asks for a folder with the system's own window, starting at `directory`.
#[cfg(any(windows, target_os = "macos"))]
fn pick_folder(directory: Option<std::path::PathBuf>) -> Task<Message> {
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
    }
    Task::perform(dialog.pick_folder(), |folder| {
        Message::FolderPicked(folder.map(|folder| folder.path().to_owned()))
    })
}

/// There is no window to ask with that does not run another program found
/// by its name, so nothing is asked.
#[cfg(not(any(windows, target_os = "macos")))]
fn pick_folder(_directory: Option<std::path::PathBuf>) -> Task<Message> {
    Task::none()
}

/// The command that goes to `folder` in `shell`, unless its name cannot be
/// written on a line.
fn go_to(folder: &std::path::Path, shell: Shell) -> Option<String> {
    let path = folder.to_str()?;
    if !folder.is_absolute() || path.chars().any(char::is_control) {
        return None;
    }
    let path = completion::quote(path, false, shell);
    Some(match shell {
        // Brackets in a name would otherwise be a pattern.
        Shell::PowerShell => format!("Set-Location -LiteralPath {path}"),
        _ => format!("cd {path}"),
    })
}

/// The git branch of `directory`, read on a thread of its own as completion
/// does (ADR 0024).
async fn read_branch(directory: Option<std::path::PathBuf>) -> Option<String> {
    let directory = directory.filter(|directory| directory.is_absolute())?;
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name("woop-branch".to_owned())
        .spawn(move || {
            let _ = sender.send(lookup::git_branch(&directory));
        })
        .ok()?;
    receiver.await.ok().flatten()
}

/// The user's home directory, for `~`.
fn home_directory() -> Option<std::path::PathBuf> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(variable)
        .map(std::path::PathBuf::from)
        .filter(|home| home.is_absolute())
}

/// Reads what `lookup` asks for on a thread of its own, so that a slow or
/// hung file system never blocks the window (ADR 0023, 0024).
async fn lookup_off_thread(lookup: Lookup) -> Arc<[completion::Entry]> {
    let names = |names: Vec<String>| {
        names
            .into_iter()
            .map(|name| completion::Entry {
                name,
                is_dir: false,
            })
            .collect()
    };
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    let started = std::thread::Builder::new()
        .name("woop-completion".to_owned())
        .spawn(move || {
            let entries = match lookup {
                Lookup::Directory(directory, prefix, ignore_case) => {
                    completion::list_directory(&directory, &prefix, ignore_case)
                }
                Lookup::Git(start, which) => names(lookup::git_names(&start, which)),
                Lookup::SshHosts(home) => names(lookup::ssh_hosts(&home)),
            };
            let _ = sender.send(entries);
        });
    if started.is_err() {
        return Arc::from([]);
    }
    receiver.await.map_or_else(|_| Arc::from([]), Arc::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_folders_are_quoted_for_the_shell() {
        use std::path::Path;
        let root = if cfg!(windows) { "C:/" } else { "/" };
        let go = |name: &str, shell| go_to(Path::new(&format!("{root}{name}")), shell);
        assert_eq!(go("a", Shell::Bash), Some(format!("cd {root}a")));
        let hostile = go("x'; rm -rf y; '$(z)", Shell::Bash).expect("a command");
        assert_eq!(hostile, format!("cd '{root}x'\\''; rm -rf y; '\\''$(z)'"));
        let hostile = go("x'; calc; '", Shell::PowerShell).expect("a command");
        assert_eq!(
            hostile,
            format!("Set-Location -LiteralPath '{root}x''; calc; '''")
        );
        assert_eq!(go("a\nrm b", Shell::Bash), None);
        assert_eq!(go_to(Path::new("relative"), Shell::Bash), None);
    }

    #[test]
    fn commands_with_hidden_characters_are_not_brought_back() {
        assert!(is_plain("git log\n--oneline ñ 漢"));
        for hidden in [
            "ls \u{202e}txt",
            "ls \u{200b}x",
            "ls\u{1b}[2J",
            "a\u{2066}b",
        ] {
            assert!(!is_plain(hidden), "{hidden:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn directories_of_git_bash_are_windows_paths() {
        assert_eq!(
            native_path("/c/Users/me"),
            std::path::PathBuf::from(r"C:\Users\me")
        );
        assert_eq!(native_path(r"D:\x"), std::path::PathBuf::from(r"D:\x"));
    }

    fn request(line: &str, shell: Shell) -> completion::PathRequest {
        completion::PathRequest {
            line: 0,
            word: completion::word_before(line, line.len(), shell),
            cursor: line.len(),
            shell,
            ignore_case: false,
            separator: '/',
        }
    }

    #[test]
    fn commands_are_left_to_the_shell_and_arguments_are_paths() {
        let paths = |line: &str, shell| completes_paths(line, &request(line, shell));
        assert!(!paths("gi", Shell::Bash));
        assert!(!paths("", Shell::Bash));
        assert!(!paths("ls; gi", Shell::Bash));
        assert!(!paths("ls | gr", Shell::Zsh));
        assert!(paths("ls sr", Shell::Bash));
        assert!(paths("ls ", Shell::Bash));
        assert!(paths("./scr", Shell::Bash));
        assert!(paths("~/bin/x", Shell::Fish));
        assert!(paths("bin/x", Shell::Bash));
        assert!(paths(r"bin\x", Shell::PowerShell));
        assert!(!paths(r"bin\x", Shell::Bash));
    }
}
