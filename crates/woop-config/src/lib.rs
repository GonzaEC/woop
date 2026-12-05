//! Woop's configuration file (ADR 0020).
//!
//! The user's `config.toml` is read, validated and turned into [`Config`],
//! whose types are Woop's own: the interface converts them into fonts,
//! colours and the shell command. [`watch`] reports changes to the file so
//! they apply without restarting.

pub mod edit;
mod keys;
pub mod spec;
pub mod state;
mod theme;
mod trust;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

pub use keys::{Action, ChordKey, KeyChord, NamedKey};
pub use theme::{Colors, Rgb, THEMES};
pub use trust::{only_the_user_writes, open_regular};

/// Largest configuration file read, in bytes.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// Longest text accepted for a name, the program or an argument.
const MAX_TEXT_CHARS: usize = 4_096;

/// Most arguments accepted for the shell.
const MAX_ARGS: usize = 64;

/// Font sizes accepted, in points.
/// Sizes of the font that are accepted.
pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 6.0..=72.0;

/// Heights of a row accepted, relative to the font size.
pub const LINE_HEIGHTS: std::ops::RangeInclusive<f32> = 1.0..=2.0;

/// Height of a row when the file sets none (ADR 0059).
pub const DEFAULT_LINE_HEIGHT: f32 = 1.4;

/// Font size used when the file sets none.
pub const DEFAULT_FONT_SIZE: f32 = 13.0;

/// Longest error message kept, so a strange file cannot produce a huge one.
const MAX_ERROR_CHARS: usize = 600;

/// The settings Woop runs with.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// The font of the grid and the command editor.
    pub font: Font,
    /// The shell started in new panes; `None` uses the user's default.
    pub shell: Option<Shell>,
    /// The name of the theme.
    pub theme: String,
    /// Whether the interface moves.
    pub animations: bool,
    /// Whether the desktop says when an agent needs the user.
    pub notifications: bool,
    /// Whether the sessions of the last run are opened again.
    pub restore: bool,
    /// The colours, from a theme and the user's overrides.
    pub colors: Colors,
    /// Shortcuts the user changed: an action's new shortcut, or `None` to
    /// remove it. Other actions keep their default shortcuts.
    pub keys: Vec<(Action, Option<KeyChord>)>,
    /// Command-line agents that can run in sessions of their own (ADR
    /// 0031); the built-in ones unless the configuration lists its own.
    pub agents: Vec<Agent>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font: Font::default(),
            shell: None,
            theme: THEMES[0].to_owned(),
            animations: true,
            notifications: false,
            restore: true,
            colors: Colors::dark(),
            keys: Vec::new(),
            agents: Agent::defaults(),
        }
    }
}

/// Font settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// The font family; `None` uses the platform's monospace font.
    pub family: Option<String>,
    /// The size in points.
    pub size: f32,
    /// The height of a row, relative to the size.
    pub line_height: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: None,
            size: DEFAULT_FONT_SIZE,
            line_height: DEFAULT_LINE_HEIGHT,
        }
    }
}

/// The shell program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    /// The program, by name (looked up in `PATH`) or by path.
    pub program: String,
    /// Arguments passed to it.
    pub args: Vec<String>,
}

/// Most agents in the configuration.
const MAX_AGENTS: usize = 32;

/// A command-line agent that runs in a session of its own (ADR 0031).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The name shown on its sessions.
    pub name: String,
    /// The program, by name (looked up in `PATH`) or by path.
    pub program: String,
    /// Arguments passed to it.
    pub args: Vec<String>,
}

impl Agent {
    /// The agents offered when the configuration lists none; only those
    /// installed are shown.
    pub fn defaults() -> Vec<Self> {
        [
            ("Claude Code", "claude"),
            ("Codex", "codex"),
            ("Gemini", "gemini"),
        ]
        .into_iter()
        .map(|(name, program)| Self {
            name: name.to_owned(),
            program: program.to_owned(),
            args: Vec::new(),
        })
        .collect()
    }
}

/// Why the configuration could not be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read {path}: {message}")]
    Read {
        /// The file.
        path: String,
        /// The reason.
        message: String,
    },
    /// The file could not be written.
    #[error("cannot save {path}: {message}")]
    Write {
        /// The file.
        path: String,
        /// The reason.
        message: String,
    },
    /// The file is larger than Woop reads.
    #[error("{path} is larger than {MAX_FILE_BYTES} bytes")]
    TooLarge {
        /// The file.
        path: String,
    },
    /// Other users can change the file, which chooses the program Woop runs.
    #[error("{path} can be changed by other users; fix its permissions to use it")]
    NotPrivate {
        /// The file or directory.
        path: String,
    },
    /// The file is not valid TOML, or does not match what Woop expects.
    #[error("{0}")]
    Invalid(String),
}

/// The configuration file's path, if the user's configuration directory is
/// known: `%APPDATA%\woop\config.toml` on Windows, otherwise
/// `$XDG_CONFIG_HOME/woop/config.toml` or `~/.config/woop/config.toml`.
pub fn path() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
    };
    let dir = if cfg!(windows) {
        absolute("APPDATA")?
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| Some(absolute("HOME")?.join(".config")))?
    };
    Some(dir.join("woop").join("config.toml"))
}

/// Reads the configuration at `path`. A missing file gives `Ok(None)`.
pub fn load(path: &Path) -> Result<Option<Config>, ConfigError> {
    match read_private(path)? {
        Some(text) => parse(&text).map(Some),
        None => Ok(None),
    }
}

/// Reads a file of the user's configuration directory as text, refusing
/// one that is not a regular file, is too large or, on Unix, could be
/// changed by others. A missing file gives `Ok(None)`.
fn read_private(path: &Path) -> Result<Option<String>, ConfigError> {
    let shown = path.display().to_string();
    let read_error = |error: std::io::Error| ConfigError::Read {
        path: shown.clone(),
        message: error.to_string(),
    };
    // The directory first: if others could write it, they could have put a
    // pipe there, and opening it would block until something writes to it.
    check_private_dir(path)?;
    // Everything else is checked on the open file, not on the path again, so
    // the file cannot be swapped between the checks and the read.
    let file = match trust::open_regular(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(read_error(error)),
    };
    let metadata = file.metadata().map_err(read_error)?;
    // Devices and pipes could be read forever or block the reader.
    if !metadata.is_file() {
        return Err(ConfigError::Invalid(format!(
            "{shown} is not a regular file"
        )));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(ConfigError::TooLarge { path: shown });
    }
    check_private(path, &metadata)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, MAX_FILE_BYTES + 1),
        &mut bytes,
    )
    .map_err(read_error)?;
    // The file may have grown since it was measured.
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ConfigError::TooLarge { path: shown });
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| ConfigError::Invalid(format!("{shown} is not valid UTF-8 text")))
}

/// On Unix, refuses a file that is not the user's or that others can write:
/// it chooses the program Woop runs.
#[cfg(unix)]
fn check_private(path: &Path, metadata: &std::fs::Metadata) -> Result<(), ConfigError> {
    if trust::is_private_file(metadata) {
        return Ok(());
    }
    Err(ConfigError::NotPrivate {
        path: path.display().to_string(),
    })
}

/// On Unix, refuses a file in a directory that other users can write, where
/// they could replace it, or under one where they could replace that.
#[cfg(unix)]
fn check_private_dir(path: &Path) -> Result<(), ConfigError> {
    use std::os::unix::fs::PermissionsExt;
    let open = |directory: &&Path| {
        // Even with the sticky bit: anyone could have made the file.
        std::fs::metadata(directory)
            .is_ok_and(|metadata| metadata.permissions().mode() & 0o022 != 0)
    };
    let shared = path.parent().filter(open).map(Path::to_owned);
    match shared.or_else(|| trust::first_shared_directory(path)) {
        Some(directory) => Err(ConfigError::NotPrivate {
            path: directory.display().to_string(),
        }),
        None => Ok(()),
    }
}

/// Elsewhere, directories in the user's profile are private to the user.
#[cfg(not(unix))]
fn check_private_dir(_path: &Path) -> Result<(), ConfigError> {
    Ok(())
}

/// Elsewhere, files in the user's profile are private to the user.
#[cfg(not(unix))]
fn check_private(_path: &Path, _metadata: &std::fs::Metadata) -> Result<(), ConfigError> {
    Ok(())
}

/// Parses and validates configuration text.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let raw: RawConfig = toml::from_str(text).map_err(|error| invalid(error.to_string()))?;
    let mut config = Config::default();

    if let Some(font) = raw.font {
        if let Some(family) = font.family {
            config.font.family = Some(text_setting("font.family", family)?);
        }
        if let Some(size) = font.size {
            let size = size.value();
            if !FONT_SIZES.contains(&size) {
                return Err(invalid(format!(
                    "font.size must be between {} and {}, not {size}",
                    FONT_SIZES.start(),
                    FONT_SIZES.end()
                )));
            }
            config.font.size = size;
        }
        if let Some(height) = font.line_height {
            let height = height.value();
            if !LINE_HEIGHTS.contains(&height) {
                return Err(invalid(format!(
                    "font.line_height must be between {} and {}, not {height}",
                    LINE_HEIGHTS.start(),
                    LINE_HEIGHTS.end()
                )));
            }
            config.font.line_height = height;
        }
    }

    if let Some(shell) = raw.shell {
        let program = text_setting("shell.program", shell.program)?;
        let args = command_args("shell.args", shell.args)?;
        config.shell = Some(Shell { program, args });
    }

    if let Some(agents) = raw.agents {
        if agents.len() > MAX_AGENTS {
            return Err(invalid(format!("more than {MAX_AGENTS} agents")));
        }
        config.agents = agents
            .into_iter()
            .map(|agent| {
                Ok(Agent {
                    name: text_setting("agents.name", agent.name)?,
                    program: text_setting("agents.program", agent.program)?,
                    args: command_args("agents.args", agent.args)?,
                })
            })
            .collect::<Result<_, ConfigError>>()?;
    }

    if let Some(colors) = raw.colors {
        if let Some(theme) = colors.theme() {
            config.theme = theme.to_owned();
        }
        config.colors = colors.resolve()?;
    }

    if let Some(interface) = raw.interface {
        config.animations = interface.animations.unwrap_or(config.animations);
        config.restore = interface.restore.unwrap_or(config.restore);
        config.notifications = interface.notifications.unwrap_or(config.notifications);
    }

    if let Some(keys) = raw.keys {
        config.keys = keys::parse_bindings(keys)?;
    }
    Ok(config)
}

/// Calls `on_change` from a background thread whenever the file at `path`
/// is created, changed or removed, checking its modification time and size
/// every `interval`. The thread runs until the program exits.
pub fn watch(path: PathBuf, interval: Duration, on_change: impl Fn() + Send + 'static) {
    let stamp = |path: &Path| -> Option<(SystemTime, u64)> {
        let metadata = std::fs::metadata(path).ok()?;
        Some((metadata.modified().ok()?, metadata.len()))
    };
    // Taken now, not when the thread starts: a change made in between would
    // otherwise become the starting point and never be reported.
    let mut last = stamp(&path);
    let spawned = std::thread::Builder::new()
        .name("woop-config-watch".into())
        .spawn(move || {
            loop {
                std::thread::sleep(interval);
                let now = stamp(&path);
                if now != last {
                    last = now;
                    on_change();
                }
            }
        });
    if let Err(error) = spawned {
        eprintln!("woop: cannot watch the configuration file: {error}");
    }
}

/// Most lines of an error message shown.
const MAX_ERROR_LINES: usize = 8;

fn invalid(message: String) -> ConfigError {
    // The message can quote the file: control and direction-changing
    // characters are replaced, and its length bounded, so it shows as text.
    let message: String = message
        .trim()
        .lines()
        .take(MAX_ERROR_LINES)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .map(|ch| {
            if (ch.is_control() && ch != '\n') || is_direction_override(ch) {
                '\u{FFFD}'
            } else {
                ch
            }
        })
        .take(MAX_ERROR_CHARS)
        .collect();
    let mut message = message;
    if message.is_empty() {
        message.push_str("invalid configuration");
    }
    ConfigError::Invalid(message)
}

/// A non-empty setting of bounded length.
fn text_setting(name: &str, value: String) -> Result<String, ConfigError> {
    let value = bounded(name, value)?;
    if value.trim().is_empty() {
        return Err(invalid(format!("{name} must not be empty")));
    }
    Ok(value)
}

fn bounded(name: &str, value: String) -> Result<String, ConfigError> {
    if value.chars().count() > MAX_TEXT_CHARS {
        return Err(invalid(format!(
            "{name} is longer than {MAX_TEXT_CHARS} characters"
        )));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || is_direction_override(ch))
    {
        return Err(invalid(format!("{name} contains a control character")));
    }
    Ok(value)
}

/// Characters that change the direction of the text around them.
fn is_direction_override(ch: char) -> bool {
    matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    font: Option<RawFont>,
    shell: Option<RawShell>,
    colors: Option<theme::RawColors>,
    keys: Option<std::collections::BTreeMap<String, String>>,
    agents: Option<Vec<RawAgent>>,
    interface: Option<RawInterface>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFont {
    family: Option<String>,
    size: Option<Number>,
    line_height: Option<Number>,
}

/// A number written with or without a fraction (`14` or `13.5`).
#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Integer(i64),
    Float(f64),
}

impl Number {
    fn value(&self) -> f32 {
        match *self {
            Self::Integer(value) => value as f32,
            Self::Float(value) => value as f32,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShell {
    program: String,
    args: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAgent {
    name: String,
    program: String,
    args: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInterface {
    animations: Option<bool>,
    restore: Option<bool>,
    notifications: Option<bool>,
}

/// A program's arguments: at most [`MAX_ARGS`], each bounded and printable.
fn command_args(name: &str, args: Option<Vec<String>>) -> Result<Vec<String>, ConfigError> {
    let args = args.unwrap_or_default();
    if args.len() > MAX_ARGS {
        return Err(invalid(format!(
            "{name} has more than {MAX_ARGS} arguments"
        )));
    }
    args.into_iter().map(|arg| bounded(name, arg)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_gives_the_defaults() {
        assert_eq!(parse("").expect("valid"), Config::default());
        let programs: Vec<_> = Config::default()
            .agents
            .into_iter()
            .map(|agent| agent.program)
            .collect();
        assert_eq!(programs, ["claude", "codex", "gemini"]);
    }

    #[test]
    fn agents_in_the_configuration_replace_the_built_in_ones() {
        let config = parse(
            r#"
            [[agents]]
            name = "Reviewer"
            program = "claude"
            args = ["--model", "opus"]

            [[agents]]
            name = "Local"
            program = "aider"
            "#,
        )
        .expect("valid");
        assert_eq!(config.agents.len(), 2);
        assert_eq!(config.agents[0].name, "Reviewer");
        assert_eq!(config.agents[0].args, ["--model", "opus"]);
        assert!(config.agents[1].args.is_empty());
        // An empty list means no agents at all.
        assert!(parse("agents = []").expect("valid").agents.is_empty());
    }

    #[test]
    fn agents_are_checked_like_the_shell() {
        let refused = [
            "[[agents]]\nname = \"x\u{202e}\"\nprogram = \"claude\"",
            "[[agents]]\nname = \"x\"\nprogram = \"claude\"\ncolor = 1",
            "[[agents]]\nname = \"x\"",
        ];
        for text in refused {
            assert!(parse(text).is_err(), "{text:?}");
        }
        let many: String = (0..=MAX_AGENTS)
            .map(|index| format!("[[agents]]\nname = \"a{index}\"\nprogram = \"p\"\n"))
            .collect();
        assert!(
            parse(&many)
                .expect_err("too many")
                .to_string()
                .contains("agents")
        );
    }

    #[test]
    fn reads_every_setting() {
        let config = parse(
            r##"
            [font]
            family = "Cascadia Mono"
            size = 13.5

            [shell]
            program = "pwsh.exe"
            args = ["-NoLogo"]

            [colors]
            theme = "light"
            background = "#101010"
            "##,
        )
        .expect("valid");
        assert_eq!(config.font.family.as_deref(), Some("Cascadia Mono"));
        assert_eq!(config.font.size, 13.5);
        assert_eq!(
            config.shell,
            Some(Shell {
                program: "pwsh.exe".into(),
                args: vec!["-NoLogo".into()]
            })
        );
        assert_eq!(config.colors.background, Rgb(0x10, 0x10, 0x10));
        assert_eq!(config.colors.foreground, Colors::light().foreground);
    }

    #[test]
    fn reads_shortcuts() {
        let config = parse(
            r#"
            [keys]
            focus-left = "Ctrl+Alt+Left"
            split-down = "none"
            copy-last-command = "Ctrl+Shift+Y"
            "#,
        )
        .expect("valid");
        assert_eq!(
            config.keys,
            [
                (
                    Action::CopyLastCommandLine,
                    Some(KeyChord::ctrl(ChordKey::Char('y')).shift())
                ),
                (
                    Action::FocusLeft,
                    Some(KeyChord::ctrl(ChordKey::Named(NamedKey::Left)).with_alt())
                ),
                (Action::SplitDown, None),
            ]
        );
    }

    #[test]
    fn rejects_unknown_actions_and_bad_shortcuts() {
        let error = |text: &str| parse(text).expect_err(text).to_string();
        assert!(error("[keys]\nnew-tabs = \"Ctrl+T\"").contains("new-tabs"));
        assert!(error("[keys]\nnew-tab = \"T\"").contains("needs Ctrl"));
        assert!(error("[keys]\nnew-tab = 5").contains("new-tab"));
        assert!(
            error("[keys]\nnew-tab = \"Ctrl+Shift+Y\"\npaste = \"ctrl+shift+y\"")
                .contains("same shortcut")
        );
    }

    #[test]
    fn whole_font_sizes_are_accepted() {
        assert_eq!(parse("[font]\nsize = 16").expect("valid").font.size, 16.0);
    }

    #[test]
    fn the_height_of_a_row_can_be_chosen_within_bounds() {
        let height = |text: &str| parse(text).expect("valid").font.line_height;
        assert_eq!(height(""), DEFAULT_LINE_HEIGHT);
        assert_eq!(height("[font]\nline_height = 1.6"), 1.6);
        assert_eq!(height("[font]\nline_height = 2"), 2.0);
        let error = |text: &str| parse(text).expect_err(text).to_string();
        assert!(error("[font]\nline_height = 0.5").contains("between 1 and 2"));
        assert!(error("[font]\nline_height = nan").contains("line_height"));
        assert!(error("[font]\nline_height = inf").contains("line_height"));
    }

    #[test]
    fn rejects_typos_and_bad_values_with_a_reason() {
        let error = |text: &str| parse(text).expect_err(text).to_string();
        assert!(error("[font]\nsise = 12").contains("sise"));
        assert!(error("[fonts]\nsize = 12").contains("fonts"));
        assert!(error("[font]\nsize = 200").contains("between 6 and 72"));
        assert!(error("[font]\nsize = \"big\"").contains("size"));
        assert!(error("[font]\nfamily = \"\"").contains("must not be empty"));
        assert!(error("[shell]\nargs = []").contains("program"));
        assert!(error("[colors]\nbackground = \"red\"").contains("#rrggbb"));
        assert!(error("[colors]\ntheme = \"neon\"").contains("dark"));
        assert!(error("[colors]\nansi = [\"#000000\"]").contains("16"));
        assert!(error("not toml at all").contains("line 1"));
    }

    #[test]
    fn bounds_what_it_accepts() {
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        assert!(parse(&format!("[shell]\nprogram = \"{long}\"")).is_err());
        let args = vec!["\"a\""; MAX_ARGS + 1].join(",");
        assert!(parse(&format!("[shell]\nprogram = \"sh\"\nargs = [{args}]")).is_err());
        assert!(parse("[shell]\nprogram = \"sh\\u0000\"").is_err());
        // Deep nesting is refused by the parser instead of overflowing the
        // stack.
        let deep = format!("x = {}{}", "[".repeat(10_000), "]".repeat(10_000));
        assert!(parse(&deep).is_err());
    }

    #[test]
    fn error_messages_show_as_plain_text() {
        let ConfigError::Invalid(message) =
            parse("\"\\u001b[2J\\u202e\\n\\n\\n\\n\\n\\n\\n\\n\\n\\n\" = 1")
                .expect_err("unknown key")
        else {
            panic!("not an invalid-file error");
        };
        assert!(
            !message.contains('\u{1b}') && !message.contains('\u{202e}'),
            "{message:?}"
        );
        assert!(message.lines().count() <= MAX_ERROR_LINES, "{message:?}");
        assert!(parse("[font]\nfamily = \"Mono\\u0007\"").is_err());
        assert!(parse("[shell]\nprogram = \"sh\"\nargs = [\"a\\nb\"]").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_files_that_are_not_regular() {
        let dir = scratch("special");
        let link = dir.join("config.toml");
        std::os::unix::fs::symlink("/dev/zero", &link).expect("symlink");
        assert!(load(&link).is_err(), "a device is not read");
    }

    #[test]
    fn error_messages_are_bounded() {
        let text = format!("[font]\nfamily = \"{}", "y".repeat(50_000));
        let ConfigError::Invalid(message) = parse(&text).expect_err("unterminated") else {
            panic!("not an invalid-file error");
        };
        assert!(message.chars().count() <= MAX_ERROR_CHARS);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("woop-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let dir = scratch("missing");
        assert_eq!(load(&dir.join("config.toml")), Ok(None));
    }

    #[test]
    fn loads_a_file_and_refuses_large_ones() {
        let dir = scratch("load");
        let path = dir.join("config.toml");
        std::fs::write(&path, "[font]\nsize = 20\n").expect("write");
        assert_eq!(
            load(&path).expect("valid").expect("present").font.size,
            20.0
        );

        std::fs::write(&path, "#".repeat(MAX_FILE_BYTES as usize + 1)).expect("write");
        assert!(matches!(load(&path), Err(ConfigError::TooLarge { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_files_others_can_change() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("private");
        let path = dir.join("config.toml");
        std::fs::write(&path, "").expect("write");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("chmod");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).expect("chmod");
        assert!(matches!(load(&path), Err(ConfigError::NotPrivate { .. })));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        assert!(load(&path).is_ok());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).expect("chmod");
        assert!(matches!(load(&path), Err(ConfigError::NotPrivate { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_planted_by_others_does_not_block() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("fifo");
        let path = dir.join("config.toml");
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("run mkfifo");
        assert!(made.success());
        // Others can write the directory, so they could have made the pipe:
        // it is refused before it is opened, which would block.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).expect("chmod");
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(load(&path));
        });
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("load returned without blocking");
        assert!(matches!(result, Err(ConfigError::NotPrivate { .. })));
    }

    #[test]
    fn watching_reports_changes() {
        let dir = scratch("watch");
        let path = dir.join("config.toml");
        let (sender, changes) = std::sync::mpsc::channel();
        watch(path.clone(), Duration::from_millis(20), move || {
            let _ = sender.send(());
        });
        // Written right after `watch` returns, before its thread may have
        // started: the change must still be seen (this failed in CI when the
        // starting point was taken by the thread).
        std::fs::write(&path, "[font]\nsize = 12\n").expect("write");
        assert!(
            changes.recv_timeout(Duration::from_secs(10)).is_ok(),
            "the new file was not noticed"
        );
    }
}
