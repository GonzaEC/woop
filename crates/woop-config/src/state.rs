//! What Woop remembers from one run to the next (ADR 0039): the sessions,
//! their directories and splits, the window, and the sessions the user
//! archived (ADR 0061). No command, output or history is kept.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml_edit::{Array, DocumentMut, InlineTable, Value, value};

use crate::{ConfigError, edit, invalid};

/// Most sessions remembered.
const MAX_TABS: usize = 32;

/// Most panes remembered, of all sessions.
const MAX_PANES: usize = 48;

/// Longest name of a session, in characters.
const MAX_NAME: usize = 64;

/// Most sessions kept archived; the oldest go first.
pub const MAX_ARCHIVED: usize = 32;

/// What is remembered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The window's size.
    pub window: Option<(f32, f32)>,
    /// The sidebar's width, and whether it is shown.
    pub sidebar: Option<(f32, bool)>,
    /// The sessions, in order.
    pub tabs: Vec<Tab>,
    /// The session that was shown.
    pub active: usize,
    /// The sessions the user archived, the latest first.
    pub archived: Vec<Archived>,
    /// The user has seen the welcome of the first start (ADR 0067).
    pub welcomed: bool,
}

/// A session the user archived, to open again later: what it was, not
/// what it did.
#[derive(Debug, Clone, PartialEq)]
pub struct Archived {
    /// Its name, as it was shown.
    pub name: String,
    /// The directory it was in.
    pub directory: Option<PathBuf>,
    /// The name of the agent it ran, from the agents Woop knows; a shell
    /// if none.
    pub agent: Option<String>,
    /// When it was archived, in seconds since 1970.
    pub when: u64,
    /// The user gave it its name: it keeps it when it opens again. A name
    /// Woop chose is chosen again.
    pub named: bool,
}

/// A name as it may be kept and shown: without control characters or
/// changes of direction, and bounded.
fn clean_name(name: &str) -> Option<String> {
    let hidden = |ch: char| ch.is_control() || crate::is_direction_override(ch);
    let name: String = name
        .chars()
        .filter(|&ch| !hidden(ch))
        .take(MAX_NAME)
        .collect();
    (!name.trim().is_empty()).then_some(name)
}

/// A session.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    /// The name the user gave it.
    pub name: Option<String>,
    /// How its panes are laid out.
    pub layout: Layout,
}

/// A pane, or two parts side by side.
#[derive(Debug, Clone, PartialEq)]
pub enum Layout {
    /// A pane, in this directory.
    Pane(Option<PathBuf>),
    /// A split: one above the other if `stacked`, with `ratio` for the first.
    Split {
        /// One above the other.
        stacked: bool,
        /// The share of the first, from 0 to 1.
        ratio: f32,
        /// The left or top part.
        first: Box<Layout>,
        /// The right or bottom part.
        second: Box<Layout>,
    },
}

/// The file's path: `%LOCALAPPDATA%\woop\state.toml` on Windows, otherwise
/// `$XDG_STATE_HOME/woop/state.toml` or `~/.local/state/woop/state.toml`.
pub fn path() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
    };
    let dir = if cfg!(windows) {
        absolute("LOCALAPPDATA")?
    } else {
        absolute("XDG_STATE_HOME").or_else(|| Some(absolute("HOME")?.join(".local/state")))?
    };
    Some(dir.join("woop").join("state.toml"))
}

/// Reads what is remembered. Anything wrong with the file means nothing is.
pub fn load(path: &Path) -> Option<State> {
    parse(&crate::read_private(path).ok()??).ok()
}

/// Remembers `state`, in a file only the user can read or change.
pub fn save(path: &Path, state: &State) -> Result<(), ConfigError> {
    let failed = |error: std::io::Error| ConfigError::Write {
        path: path.display().to_string(),
        message: error.to_string(),
    };
    let directory = path
        .parent()
        .ok_or_else(|| invalid("the state file has no directory".into()))?;
    edit::create_private_dir(directory).map_err(failed)?;
    crate::check_private_dir(path)?;
    edit::replace(path, directory, &write(state)).map_err(failed)
}

/// A directory as it may be written: text, absolute, and not on a network
/// share, which opening at the next start could connect to.
fn keepable(directory: &Path) -> Option<&str> {
    let text = directory.to_str()?;
    let plain = directory.is_absolute() && !text.chars().any(char::is_control);
    (plain && is_local(text) && text.len() <= 4_096).then_some(text)
}

/// Whether a path cannot be a network share or a device, however its
/// separators are written: on Windows, only `C:\` and the like are not.
fn is_local(path: &str) -> bool {
    let mut chars = path.chars();
    let drive = chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && chars.next() == Some(':')
        && matches!(chars.next(), Some('\\' | '/'));
    let slash = |ch: char| matches!(ch, '/' | '\\');
    let share = path.starts_with(slash) && path[1..].starts_with(slash);
    if cfg!(windows) { drive } else { !share }
}

fn write(state: &State) -> String {
    let mut document = DocumentMut::new();
    document.insert("active", value(i64::try_from(state.active).unwrap_or(0)));
    if let Some((width, height)) = state.window {
        let size: Array = [f64::from(width), f64::from(height)].into_iter().collect();
        document.insert("window", value(size));
    }
    if let Some((width, shown)) = state.sidebar {
        document.insert("sidebar-width", value(f64::from(width)));
        document.insert("sidebar-shown", value(shown));
    }
    let mut tabs = Array::new();
    let mut panes = 0;
    for tab in state.tabs.iter().take(MAX_TABS) {
        panes += count(&tab.layout);
        if panes > MAX_PANES {
            break;
        }
        let mut table = InlineTable::new();
        if let Some(name) = &tab.name {
            table.insert("name", name.as_str().into());
        }
        let mut nodes = Array::new();
        write_layout(&tab.layout, &mut nodes);
        table.insert("layout", Value::Array(nodes));
        tabs.push(table);
    }
    document.insert("tabs", value(tabs));
    let mut archived = Array::new();
    for session in state.archived.iter().take(MAX_ARCHIVED) {
        let Some(name) = clean_name(&session.name) else {
            continue;
        };
        let mut table = InlineTable::new();
        table.insert("name", name.into());
        if let Some(directory) = session.directory.as_deref().and_then(keepable) {
            table.insert("directory", directory.into());
        }
        if let Some(agent) = session.agent.as_deref().and_then(clean_name) {
            table.insert("agent", agent.into());
        }
        table.insert("when", i64::try_from(session.when).unwrap_or(0).into());
        table.insert("named", session.named.into());
        archived.push(table);
    }
    document.insert("archived", value(archived));
    if state.welcomed {
        document.insert("welcomed", value(true));
    }
    document.to_string()
}

fn count(layout: &Layout) -> usize {
    match layout {
        Layout::Pane(_) => 1,
        Layout::Split { first, second, .. } => count(first) + count(second),
    }
}

/// The parts of `layout` in order: a split, its first part, its second.
fn write_layout(layout: &Layout, nodes: &mut Array) {
    let mut table = InlineTable::new();
    match layout {
        Layout::Pane(directory) => {
            let directory = directory.as_deref().and_then(keepable);
            table.insert("directory", directory.unwrap_or_default().into());
            nodes.push(table);
        }
        Layout::Split {
            stacked,
            ratio,
            first,
            second,
        } => {
            table.insert("ratio", f64::from(*ratio).into());
            table.insert("stacked", (*stacked).into());
            nodes.push(table);
            write_layout(first, nodes);
            write_layout(second, nodes);
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawState {
    #[serde(default)]
    active: usize,
    window: Option<[f32; 2]>,
    sidebar_width: Option<f32>,
    sidebar_shown: Option<bool>,
    #[serde(default)]
    tabs: Vec<RawTab>,
    #[serde(default)]
    archived: Vec<toml::Value>,
    /// Missing from files written before the welcome existed (ADR 0067).
    welcomed: Option<bool>,
}

#[derive(Deserialize)]
struct RawArchived {
    name: String,
    directory: Option<String>,
    agent: Option<String>,
    when: Option<i64>,
    /// Missing from files written before it was kept.
    named: Option<bool>,
}

#[derive(Deserialize)]
struct RawTab {
    name: Option<String>,
    layout: Vec<RawNode>,
}

#[derive(Deserialize)]
struct RawNode {
    directory: Option<String>,
    ratio: Option<f32>,
    #[serde(default)]
    stacked: bool,
}

/// Parses and validates the file's text.
pub fn parse(text: &str) -> Result<State, ConfigError> {
    let raw: RawState = toml::from_str(text).map_err(|error| invalid(error.to_string()))?;
    // A file written before the welcome existed, by a Woop that was used:
    // its user does not need welcoming.
    let welcomed = raw
        .welcomed
        .unwrap_or(!raw.tabs.is_empty() || raw.window.is_some());
    let mut panes = 0;
    let mut tabs = Vec::new();
    for tab in raw.tabs.into_iter().take(MAX_TABS) {
        panes += tab.layout.len();
        // A layout of n panes has n - 1 splits.
        if panes > 2 * MAX_PANES {
            return Err(invalid("too many panes".into()));
        }
        let mut nodes = tab.layout.into_iter();
        let layout = read_layout(&mut nodes).ok_or_else(|| invalid("a broken layout".into()))?;
        if nodes.next().is_some() {
            return Err(invalid("a broken layout".into()));
        }
        let name = tab.name.as_deref().and_then(clean_name);
        tabs.push(Tab { name, layout });
    }
    let archived = raw
        .archived
        .into_iter()
        .take(MAX_ARCHIVED)
        .filter_map(|session| {
            // One entry that cannot be read is left out, not the whole file.
            let session: RawArchived = session.try_into().ok()?;
            let name = clean_name(&session.name)?;
            let directory = session
                .directory
                .map(PathBuf::from)
                .filter(|directory| keepable(directory).is_some());
            let agent = session.agent.as_deref().and_then(clean_name);
            // Before it was kept, a name was the user's if Woop would not
            // have chosen it: an agent's, a folder's, or "Terminal".
            let named = session.named.unwrap_or_else(|| {
                let folder = directory
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|folder| folder.to_string_lossy());
                agent.as_deref() != Some(name.as_str())
                    && name != "Terminal"
                    && folder.as_deref() != Some(name.as_str())
            });
            Some(Archived {
                name,
                directory,
                agent,
                when: session
                    .when
                    .map_or(0, |when| u64::try_from(when).unwrap_or(0)),
                named,
            })
        })
        .collect();
    let within =
        |value: f32, least: f32, most: f32| value.is_finite().then(|| value.clamp(least, most));
    let window = raw
        .window
        .and_then(|[width, height]| (width > 0.0 && height > 0.0).then_some((width, height)))
        .and_then(|(width, height)| {
            Some((
                within(width, 480.0, 8_000.0)?,
                within(height, 320.0, 8_000.0)?,
            ))
        });
    let sidebar = raw
        .sidebar_width
        .and_then(|width| within(width, 160.0, 600.0))
        .map(|width| (width, raw.sidebar_shown.unwrap_or(true)));
    let active = raw.active.min(tabs.len().saturating_sub(1));
    Ok(State {
        window,
        sidebar,
        tabs,
        active,
        archived,
        welcomed,
    })
}

fn read_layout(nodes: &mut impl Iterator<Item = RawNode>) -> Option<Layout> {
    let node = nodes.next()?;
    let Some(ratio) = node.ratio else {
        let directory = node.directory.map(PathBuf::from);
        let directory = directory.filter(|directory| keepable(directory).is_some());
        return Some(Layout::Pane(directory));
    };
    if !ratio.is_finite() {
        return None;
    }
    Some(Layout::Split {
        stacked: node.stacked,
        ratio: ratio.clamp(0.05, 0.95),
        first: Box::new(read_layout(nodes)?),
        second: Box::new(read_layout(nodes)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn folder(name: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }).join(name)
    }

    fn pane(name: &str) -> Layout {
        Layout::Pane(Some(folder(name)))
    }

    fn state() -> State {
        State {
            window: Some((1200.0, 800.0)),
            sidebar: Some((300.0, false)),
            tabs: vec![
                Tab {
                    name: Some("my \"api\"".into()),
                    layout: Layout::Split {
                        stacked: true,
                        ratio: 0.25,
                        first: Box::new(pane("a b")),
                        second: Box::new(Layout::Split {
                            stacked: false,
                            ratio: 0.5,
                            first: Box::new(pane("ñ")),
                            second: Box::new(Layout::Pane(None)),
                        }),
                    },
                },
                Tab {
                    name: None,
                    layout: pane("x"),
                },
            ],
            active: 1,
            archived: vec![
                Archived {
                    name: "claude".into(),
                    directory: Some(folder("api")),
                    agent: Some("Claude Code".into()),
                    when: 1_764_900_000,
                    named: true,
                },
                Archived {
                    name: "my \"shell\"".into(),
                    directory: None,
                    agent: None,
                    when: 0,
                    named: true,
                },
            ],
            welcomed: true,
        }
    }

    #[test]
    fn whether_the_user_named_an_archived_session_is_kept() {
        let folder = if cfg!(windows) {
            "C:/work/api"
        } else {
            "/work/api"
        };
        // Written before it was kept: a name Woop would have chosen is not
        // the user's.
        let text = format!(
            "archived = [\
            {{ name = \"api\", directory = \"{folder}\" }}, \
            {{ name = \"Terminal\" }}, \
            {{ name = \"Claude Code\", agent = \"Claude Code\" }}, \
            {{ name = \"mine\", directory = \"{folder}\" }}]"
        );
        let named: Vec<bool> = parse(&text)
            .expect("valid")
            .archived
            .iter()
            .map(|session| session.named)
            .collect();
        assert_eq!(named, [false, false, false, true]);
        // Written now, it is kept as it is, even for the name of a folder.
        let text =
            format!("archived = [{{ name = \"api\", directory = \"{folder}\", named = true }}]");
        assert!(parse(&text).expect("valid").archived[0].named);
    }

    #[test]
    fn archived_sessions_are_bounded_and_clean() {
        let many = "{ name = \"x\", when = 1 },".repeat(1_000);
        let state = parse(&format!("archived = [{many}]")).expect("valid");
        assert_eq!(state.archived.len(), MAX_ARCHIVED);
        let text = "archived = [\
            { name = \"a\\u001b\\u202eb\", agent = \"c\\u0007d\", directory = \"//host/share\" },\
            { name = \"\\u001b\" },\
            { name = \"e\", agent = \"\\u0007\" }]";
        let state = parse(text).expect("valid");
        assert_eq!(
            state.archived,
            [
                Archived {
                    name: "ab".into(),
                    directory: None,
                    agent: Some("cd".into()),
                    when: 0,
                    named: true,
                },
                Archived {
                    name: "e".into(),
                    directory: None,
                    agent: None,
                    when: 0,
                    named: true,
                }
            ]
        );
        // An entry that cannot be read is left out, and only it: the rest
        // of what is remembered stays.
        let text = "tabs = [{ layout = [{}] }]\n\
            archived = [{ when = 5 }, { name = \"a\", when = -1 }, \
            { name = 7 }, { name = \"b\", when = 9 }]";
        let state = parse(text).expect("valid");
        assert_eq!(state.tabs.len(), 1);
        let kept: Vec<_> = state
            .archived
            .iter()
            .map(|session| (session.name.as_str(), session.when))
            .collect();
        assert_eq!(kept, [("a", 0), ("b", 9)]);
        // Nothing but what is described is written.
        let mut odd = State::default();
        odd.archived.push(Archived {
            name: "\u{1b}]52;c;x\u{7}".into(),
            directory: Some("\\\\host\\share".into()),
            agent: None,
            when: 3,
            named: false,
        });
        let written = write(&odd);
        assert!(
            !written.contains('\u{1b}') && !written.contains("host"),
            "{written}"
        );
    }

    #[test]
    fn what_is_remembered_reads_back() {
        assert_eq!(parse(&write(&state())).expect("valid"), state());
        assert_eq!(parse("").expect("valid"), State::default());
        // The welcome is for a first start: a file from a Woop that was used
        // before the welcome existed means it was not one.
        let older = "window = [800.0, 600.0]";
        assert!(parse(older).expect("valid").welcomed);
        assert!(
            !parse(&format!("{older}\nwelcomed = false"))
                .expect("valid")
                .welcomed
        );
        assert!(!parse("").expect("valid").welcomed);
    }

    #[test]
    fn network_and_relative_directories_are_not_opened() {
        for directory in [
            "\\\\\\\\host\\\\share",
            "//host/share",
            "/\\\\host/share",
            "\\\\/host/share",
            "/\\\\.\\\\pipe\\\\x",
            "relative",
            "",
        ] {
            let text = format!("tabs = [{{ layout = [{{ directory = \"{directory}\" }}] }}]");
            let state = parse(&text).expect("valid");
            assert_eq!(state.tabs[0].layout, Layout::Pane(None), "{directory}");
        }
        let mut network = state();
        network.tabs[0].layout = Layout::Pane(Some("\\\\host\\share".into()));
        assert!(!write(&network).contains("host"));
    }

    #[test]
    fn broken_and_huge_files_are_refused_or_cut() {
        for text in [
            "tabs = [{ layout = [] }]",
            "tabs = [{ layout = [{ ratio = 0.5 }, { directory = \"\" }] }]",
            "tabs = [{ layout = [{ directory = \"\" }, { directory = \"\" }] }]",
            "tabs = [{ layout = [{ ratio = nan }, { }, { }] }]",
            "tabs = 5",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        let many = "{ layout = [{ directory = \"\" }] },".repeat(1_000);
        let state = parse(&format!("active = 900\ntabs = [{many}]")).expect("valid");
        assert_eq!((state.tabs.len(), state.active), (MAX_TABS, MAX_TABS - 1));
        // Deep nesting is bounded by the number of panes.
        let deep = "{ ratio = 0.5 },".repeat(1_000);
        assert!(parse(&format!("tabs = [{{ layout = [{deep}] }}]")).is_err());
        let odd = parse("window = [1e9, 5.0]\nsidebar-width = 1.0").expect("valid");
        assert_eq!(odd.window, Some((8_000.0, 320.0)));
        assert_eq!(odd.sidebar, Some((160.0, true)));
        let name = "tabs = [{ name = \"a\\u001b\\u202eb\", layout = [{ }] }]";
        assert_eq!(
            parse(name).expect("valid").tabs[0].name.as_deref(),
            Some("ab")
        );
    }

    #[test]
    fn saving_creates_the_file_and_loading_reads_it() {
        let dir = std::env::temp_dir().join(format!("woop-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("woop").join("state.toml");
        assert_eq!(load(&path), None);
        save(&path, &state()).expect("saved");
        save(&path, &state()).expect("saved again");
        assert_eq!(load(&path), Some(state()));
        std::fs::write(&path, "not toml").expect("write");
        assert_eq!(load(&path), None);
    }

    proptest! {
        #[test]
        fn any_text_is_read_without_a_panic(text in "[-a-z0-9={}\\[\\]\", .\n]{0,200}") {
            let _ = parse(&text);
        }
    }
}
