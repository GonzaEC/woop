//! Changing the configuration file from the settings (ADR 0036): one setting
//! at a time, keeping the user's comments, order and everything else.

use std::io::Write;
use std::path::{Path, PathBuf};

use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};

use crate::{Action, Agent, ConfigError, KeyChord, MAX_FILE_BYTES, Shell, invalid};

/// A change to one setting. `None` goes back to the default.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// The theme, by name.
    Theme(String),
    /// The font family.
    FontFamily(Option<String>),
    /// The font size.
    FontSize(f32),
    /// The height of a row, relative to the font size.
    LineHeight(f32),
    /// The shell.
    Shell(Option<Shell>),
    /// Whether the interface moves.
    Animations(bool),
    /// Whether the sessions of the last run are opened again.
    Restore(bool),
    /// Whether the desktop says when an agent needs the user.
    Notifications(bool),
    /// An action's shortcut: another one, none at all, or the default.
    Key(Action, Shortcut),
    /// The agents.
    Agents(Option<Vec<Agent>>),
}

/// What an action's shortcut becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    /// The default one.
    Default,
    /// None.
    Removed,
    /// This one.
    Chord(KeyChord),
}

/// `text` with `change` made. Refused if the result is not a configuration
/// Woop accepts, so a change never leaves a broken file.
pub fn apply(text: &str, change: &Change) -> Result<String, ConfigError> {
    // A file that is already wrong is for the user to fix.
    crate::parse(text)?;
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| invalid(error.to_string()))?;
    let root = document.as_table_mut();
    match change {
        Change::Theme(name) => set(root, "colors", "theme", Some(value(name))),
        Change::FontFamily(family) => set(root, "font", "family", family.as_ref().map(value)),
        Change::FontSize(size) => {
            // Written as people write it: 14 or 13.5.
            let size = f64::from((size * 2.0).round() / 2.0);
            let item = if size.fract() == 0.0 {
                value(size as i64)
            } else {
                value(size)
            };
            set(root, "font", "size", Some(item));
        }
        Change::LineHeight(height) => {
            // To a tenth: 1.4, not 1.4000000953674316.
            let height = f64::from((height * 10.0).round()) / 10.0;
            set(root, "font", "line_height", Some(value(height)));
        }
        Change::Shell(None) => {
            root.remove("shell");
        }
        Change::Shell(Some(shell)) => {
            set(root, "shell", "program", Some(value(&shell.program)));
            let args = (!shell.args.is_empty()).then(|| value(array(&shell.args)));
            set(root, "shell", "args", args);
        }
        Change::Animations(on) => set(root, "interface", "animations", Some(value(*on))),
        Change::Restore(on) => set(root, "interface", "restore", Some(value(*on))),
        Change::Notifications(on) => {
            set(root, "interface", "notifications", Some(value(*on)));
        }
        Change::Key(action, shortcut) => {
            let item = match shortcut {
                Shortcut::Default => None,
                Shortcut::Removed => Some(value("none")),
                Shortcut::Chord(chord) => Some(value(chord.label(false))),
            };
            set(root, "keys", action.name(), item);
        }
        Change::Agents(agents) => set_agents(root, agents.as_deref()),
    }
    let text = document.to_string();
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(invalid("the configuration file would be too large".into()));
    }
    crate::parse(&text)?;
    Ok(text)
}

/// Makes the `[[agents]]` tables those of `agents`: the ones already there
/// stay as they were written, with their comments.
fn set_agents(root: &mut Table, agents: Option<&[Agent]>) {
    let mut tables = match root.remove("agents") {
        Some(Item::ArrayOfTables(tables)) => tables,
        _ => ArrayOfTables::new(),
    };
    let wanted = agents.unwrap_or_default();
    // What comes before the first one, such as the file's own heading, is
    // kept whoever is first afterwards.
    let heading = |tables: &ArrayOfTables| {
        let prefix = tables.get(0)?.decor().prefix()?;
        Some(prefix.as_str()?.to_owned())
    };
    let before = heading(&tables);
    let mut next = 0;
    let mut kept = ArrayOfTables::new();
    for (index, table) in tables.iter_mut().enumerate() {
        if wanted.get(next).is_some_and(|agent| is_agent(table, agent)) {
            next += 1;
            let mut table = table.clone();
            if index > 0 && kept.is_empty() {
                let own = table.decor().prefix().and_then(|prefix| prefix.as_str());
                let both = format!("{}{}", before.as_deref().unwrap_or(""), own.unwrap_or(""));
                table.decor_mut().set_prefix(both);
            }
            kept.push(table);
        }
    }
    for agent in &wanted[next..] {
        let mut table = Table::new();
        table.insert("name", value(&agent.name));
        table.insert("program", value(&agent.program));
        if !agent.args.is_empty() {
            table.insert("args", value(array(&agent.args)));
        }
        if kept.is_empty()
            && let Some(before) = before.as_deref().filter(|before| !before.trim().is_empty())
        {
            table.decor_mut().set_prefix(before);
        }
        kept.push(table);
    }
    match agents {
        None => {}
        Some([]) => {
            root.insert("agents", value(Array::new()));
        }
        Some(_) => {
            root.insert("agents", Item::ArrayOfTables(kept));
        }
    }
}

/// Whether `table` says the same as `agent`.
fn is_agent(table: &Table, agent: &Agent) -> bool {
    let text = |key: &str| table.get(key).and_then(Item::as_str);
    let args = table.get("args").and_then(Item::as_array);
    let args: Vec<&str> = args
        .map(|args| args.iter().filter_map(toml_edit::Value::as_str).collect())
        .unwrap_or_default();
    text("name") == Some(&agent.name)
        && text("program") == Some(&agent.program)
        && args == agent.args
}

/// Sets `table.key`, or removes it, keeping the comments around it.
fn set(root: &mut Table, table: &str, key: &str, item: Option<Item>) {
    let Some(item) = item else {
        if let Some(table) = root.get_mut(table).and_then(Item::as_table_like_mut) {
            table.remove(key);
        }
        return;
    };
    let entry = root
        .entry(table)
        .or_insert_with(|| Item::Table(Table::new()));
    let Some(table) = entry.as_table_like_mut() else {
        return;
    };
    match (table.get_mut(key), item) {
        (Some(Item::Value(old)), Item::Value(mut new)) => {
            // A comment at the end of the line belongs to the old value.
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        (_, item) => {
            table.insert(key, item);
        }
    }
}

fn array(values: &[String]) -> Array {
    values.iter().map(String::as_str).collect()
}

/// Makes `change` in the file at `path`, created if missing. The new file
/// takes the old one's place at once, and only the user can change it.
pub fn save(path: &Path, change: &Change) -> Result<(), ConfigError> {
    let failed = |error: std::io::Error| ConfigError::Write {
        path: path.display().to_string(),
        message: error.to_string(),
    };
    // Where the link is, too: whoever can change that directory chooses
    // what it points at.
    crate::check_private_dir(path)?;
    // A link is followed, so the file it points at is the one replaced.
    let target = destination(path).map_err(failed)?;
    let directory = target
        .parent()
        .ok_or_else(|| invalid("the configuration file has no directory".into()))?;
    create_private_dir(directory).map_err(failed)?;
    let old = crate::read_private(&target)?;
    let text = apply(old.as_deref().unwrap_or_default(), change)?;
    if old.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    replace(&target, directory, &text).map_err(failed)
}

/// Where the file at `path` is or would be: links are followed, also one
/// to a file that is not there yet.
fn destination(path: &Path) -> std::io::Result<PathBuf> {
    /// Most links followed.
    const MAX_LINKS: usize = 16;
    let mut place = path.to_owned();
    for _ in 0..MAX_LINKS {
        match std::fs::canonicalize(&place) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            found => return found,
        }
        match std::fs::read_link(&place) {
            Ok(link) => place = place.parent().unwrap_or(Path::new("")).join(link),
            Err(_) => return Ok(place),
        }
    }
    Err(std::io::Error::other("too many links"))
}

/// Writes `text` next to `target` and renames it over it.
pub(crate) fn replace(target: &Path, directory: &Path, text: &str) -> std::io::Result<()> {
    let mut unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    // Never over a file that exists, which could be a planted link.
    let (mut file, temporary): (_, PathBuf) = loop {
        let name = format!(".config-{}-{unique}.tmp", std::process::id());
        let temporary = directory.join(name);
        match private_options().create_new(true).open(&temporary) {
            Ok(file) => break (file, temporary),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => unique += 1,
            Err(error) => return Err(error),
        }
    };
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| std::fs::rename(&temporary, target));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// How a file only the user can read or change is created.
#[cfg(unix)]
fn private_options() -> std::fs::OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).mode(0o600);
    options
}

/// How a file is created; the user's profile is private to the user.
#[cfg(not(unix))]
fn private_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    options
}

/// Creates the configuration's directory, for the user only.
#[cfg(unix)]
pub(crate) fn create_private_dir(directory: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
}

/// Creates the configuration's directory.
#[cfg(not(unix))]
pub(crate) fn create_private_dir(directory: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChordKey, Config, parse};

    const FILE: &str = "# My settings\n\n[font]\nsize = 14 # comfortable\n\n[keys]\n# no tabs\nnew-tab = \"none\"\n";

    #[test]
    fn a_change_keeps_everything_else() {
        let text = apply(FILE, &Change::FontSize(16.0)).expect("valid");
        assert_eq!(text, FILE.replace("14", "16"));
        let text = apply(FILE, &Change::Theme("light".into())).expect("valid");
        assert!(text.starts_with(FILE.trim_end()), "{text}");
        assert!(text.contains("[colors]\ntheme = \"light\""), "{text}");
        let back = apply(FILE, &Change::Key(Action::NewTab, Shortcut::Default)).expect("valid");
        assert!(!back.contains("new-tab") && back.contains("# comfortable"));
    }

    #[test]
    fn a_file_that_starts_with_a_byte_order_mark_is_changed_too() {
        let text = "\u{feff}[colors]\r\ntheme = \"dark\"\r\n\r\n[font]\r\nsize = 18\r\n";
        let text = apply(text, &Change::FontSize(16.0)).expect("valid");
        let config = parse(&text).expect("valid");
        assert_eq!((config.font.size, config.theme.as_str()), (16.0, "dark"));
        assert_eq!(text.matches("[font]").count(), 1);
    }

    #[test]
    fn every_change_reads_back() {
        let shell = Shell {
            program: "pwsh".into(),
            args: vec!["-NoLogo".into(), "a \"b\" \\c".into()],
        };
        let agent = Agent {
            name: "Mine".into(),
            program: "claude".into(),
            args: vec!["--x".into()],
        };
        let chord = KeyChord::ctrl(ChordKey::Char('+')).shift();
        let changes = [
            Change::Theme("light".into()),
            Change::FontFamily(Some("Fira \"x\" Code".into())),
            Change::FontSize(13.5),
            Change::LineHeight(1.6),
            Change::Shell(Some(shell.clone())),
            Change::Animations(false),
            Change::Restore(false),
            Change::Notifications(true),
            Change::Key(Action::NewTab, Shortcut::Chord(chord)),
            Change::Key(Action::Paste, Shortcut::Removed),
            Change::Agents(Some(vec![agent.clone()])),
        ];
        let mut text = String::new();
        for change in &changes {
            text = apply(&text, change).expect("valid");
        }
        let config = parse(&text).expect("valid");
        assert_eq!(config.theme, "light");
        assert_eq!(config.font.family.as_deref(), Some("Fira \"x\" Code"));
        assert_eq!(config.font.size, 13.5);
        assert_eq!(config.font.line_height, 1.6);
        assert_eq!(config.shell, Some(shell));
        assert!(!config.animations && !config.restore && config.notifications);
        assert!(config.keys.contains(&(Action::NewTab, Some(chord))));
        assert!(config.keys.contains(&(Action::Paste, None)));
        assert_eq!(config.agents, [agent]);
        // And back to the defaults.
        for change in [
            Change::Theme("dark".into()),
            Change::FontFamily(None),
            Change::FontSize(crate::DEFAULT_FONT_SIZE),
            Change::LineHeight(crate::DEFAULT_LINE_HEIGHT),
            Change::Shell(None),
            Change::Animations(true),
            Change::Restore(true),
            Change::Notifications(false),
            Change::Key(Action::NewTab, Shortcut::Default),
            Change::Key(Action::Paste, Shortcut::Default),
            Change::Agents(None),
        ] {
            text = apply(&text, &change).expect("valid");
        }
        assert_eq!(parse(&text).expect("valid"), Config::default());
        let none = apply("", &Change::Agents(Some(Vec::new()))).expect("valid");
        assert!(parse(&none).expect("valid").agents.is_empty());
    }

    #[test]
    fn adding_and_removing_agents_keeps_the_comments() {
        let text = "# my file\n\n[[agents]]\n# the first\nname = \"A\"\nprogram = \"a\"\n\n# about b\n[[agents]]\nname = \"B\" # second\nprogram = \"b\"\nargs = [\"-x\"]\n";
        let mut agents = parse(text).expect("valid").agents;
        agents.push(Agent {
            name: "C".into(),
            program: "c".into(),
            args: Vec::new(),
        });
        let more = apply(text, &Change::Agents(Some(agents.clone()))).expect("valid");
        assert!(more.starts_with(text.trim_end()), "{more}");
        assert_eq!(parse(&more).expect("valid").agents, agents);
        // Without the first, the file's heading and the rest stay.
        let fewer = agents[1..].to_vec();
        let text = apply(&more, &Change::Agents(Some(fewer.clone()))).expect("valid");
        assert_eq!(parse(&text).expect("valid").agents, fewer);
        for comment in ["# my file", "# about b", "# second"] {
            assert!(text.contains(comment), "{text}");
        }
        assert!(!text.contains("# the first"));
        // Two that are the same: one of them is removed.
        let twice = vec![fewer[0].clone(), fewer[0].clone()];
        let text = apply("", &Change::Agents(Some(twice.clone()))).expect("valid");
        let text = apply(&text, &Change::Agents(Some(twice[1..].to_vec()))).expect("valid");
        assert_eq!(parse(&text).expect("valid").agents.len(), 1);
    }

    #[test]
    fn what_would_break_the_file_is_refused() {
        let refused = [
            Change::Theme("neon".into()),
            Change::FontSize(500.0),
            Change::LineHeight(3.0),
            Change::LineHeight(f32::NAN),
            Change::FontFamily(Some("x\u{7}".into())),
            Change::FontFamily(Some(" ".into())),
        ];
        for change in refused {
            assert!(apply(FILE, &change).is_err(), "{change:?}");
        }
        assert!(apply("not toml", &Change::FontSize(12.0)).is_err());
        let chord = Shortcut::Chord(KeyChord::ctrl(ChordKey::Char('y')));
        let text = apply("", &Change::Key(Action::NewTab, chord)).expect("valid");
        assert!(apply(&text, &Change::Key(Action::Paste, chord)).is_err());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("woop-edit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn saving_creates_replaces_and_leaves_nothing_behind() {
        let dir = scratch("save").join("woop");
        let path = dir.join("config.toml");
        save(&path, &Change::FontSize(18.0)).expect("created");
        save(&path, &Change::Theme("light".into())).expect("replaced");
        let config = crate::load(&path).expect("valid").expect("present");
        assert_eq!((config.font.size, config.theme.as_str()), (18.0, "light"));
        // A refused change leaves the file as it was.
        let before = std::fs::read_to_string(&path).expect("read");
        assert!(save(&path, &Change::FontSize(500.0)).is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("read"), before);
        assert_eq!(std::fs::read_dir(&dir).expect("list").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn saved_files_are_private_and_links_are_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("links");
        let real = dir.join("dotfiles");
        std::fs::create_dir_all(&real).expect("create");
        for directory in [&dir, &real] {
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
                .expect("chmod");
        }
        std::fs::write(real.join("woop.toml"), "").expect("write");
        std::fs::set_permissions(
            real.join("woop.toml"),
            std::fs::Permissions::from_mode(0o600),
        )
        .expect("chmod");
        let link = dir.join("config.toml");
        std::os::unix::fs::symlink(real.join("woop.toml"), &link).expect("link");
        save(&link, &Change::FontSize(20.0)).expect("saved");
        assert!(
            std::fs::symlink_metadata(&link)
                .expect("link")
                .file_type()
                .is_symlink()
        );
        let metadata = std::fs::metadata(real.join("woop.toml")).expect("file");
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        // A link to a file that is not there yet leads to it too.
        let later = dir.join("later.toml");
        std::os::unix::fs::symlink("dotfiles/new.toml", &later).expect("link");
        save(&later, &Change::FontSize(20.0)).expect("saved");
        assert!(
            std::fs::symlink_metadata(&later)
                .expect("link")
                .is_symlink()
        );
        assert!(real.join("new.toml").is_file());
        let round = dir.join("round.toml");
        std::os::unix::fs::symlink("round.toml", &round).expect("link");
        assert!(save(&round, &Change::FontSize(20.0)).is_err());
    }
}
