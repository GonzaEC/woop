//! Colours of the command as it is typed, and what is suggested to follow
//! it (ADR 0038). Both only show or offer text: nothing here decides what
//! runs.

use std::ops::Range;
use std::sync::Arc;

use iced::Color;
use iced::advanced::text::{Highlighter, highlighter};
use woop_config::spec::Command;
use woop_term::shell_integration::Shell;

use crate::completion::{self, PathRequest};
use crate::history::History;
use crate::specs::{self, Specs};
use crate::theme::Palette;

/// Longest line coloured or completed, in bytes: the rest of a longer one
/// is plain text.
const MAX_LINE: usize = 4 * 1024;

/// Most lines whose state is kept.
const MAX_LINES: usize = 1_000;

/// Most commands of the history looked at for a suggestion.
const MAX_HISTORY: usize = 20_000;

/// Longest suggestion, in characters.
const MAX_SUGGESTION: usize = 300;

/// What a piece of a command is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The program.
    Command,
    /// A subcommand its specification knows.
    Subcommand,
    /// An option.
    Option,
    /// Quoted text.
    Text,
    /// A variable.
    Variable,
    /// What separates commands, or redirects them.
    Operator,
    /// A comment.
    Comment,
}

/// What the end of a line leaves for the next one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// The quote that is open.
    quote: Option<char>,
    /// The line continues the command of the one before.
    inside: bool,
    /// Its command is still to come, after variables or a program that runs
    /// it, whose name this is.
    first: Option<String>,
    /// That command and its subcommands so far.
    path: Vec<String>,
}

/// The pieces of `line` to colour, in order and without overlaps, and the
/// state it leaves. What is in no piece is plain text.
pub fn parts(
    line: &str,
    shell: Shell,
    specs: &Specs,
    before: State,
) -> (Vec<(Range<usize>, Part)>, State) {
    let escape = if shell == Shell::PowerShell {
        '`'
    } else {
        '\\'
    };
    let ignore_case = cfg!(windows) || cfg!(target_os = "macos");
    let mut found = Vec::new();
    let mut quote = before.quote;
    // The next word is a command.
    let mut first = quote.is_none() && (!before.inside || before.first.is_some());
    // The command and its subcommands, for a line that continues it.
    let mut path = if before.inside {
        before.path
    } else {
        Vec::new()
    };
    let mut node: Option<&Command> = path.first().and_then(|name| specs.find(name, ignore_case));
    for name in path.iter().skip(1) {
        node = node.and_then(|node| subcommand(node, name));
    }
    // A program that runs the command written after it, and whether the
    // next word is the value of one of its options.
    let mut command = before.first.unwrap_or_default();
    let (mut wrapped, mut value) = (!command.is_empty(), false);
    // Where a variable given to the command ended, if its value goes on.
    let mut assigned = usize::MAX;
    let mut escaped_end = false;
    let mut chars = line.char_indices().peekable();
    // A quote left open by the line before.
    let mut start = 0;
    while let Some(&(index, ch)) = chars.peek() {
        if let Some(open) = quote {
            chars.next();
            if ch == escape && open == '"' {
                chars.next();
            } else if ch == open {
                let end = index + ch.len_utf8();
                found.push((start..end, Part::Text));
                quote = None;
            }
            continue;
        }
        start = index;
        match ch {
            ' ' | '\t' => {
                chars.next();
            }
            '\'' | '"' => {
                chars.next();
                quote = Some(ch);
                // A quoted command is still the command, unless it is the
                // value of a variable.
                first = first && (index == assigned || std::mem::take(&mut value));
            }
            ';' | '|' | '&' | '(' | ')' | '{' | '}' | '<' | '>' => {
                chars.next();
                found.push((index..index + 1, Part::Operator));
                if !matches!(ch, '<' | '>' | ')' | '}') {
                    first = true;
                    node = None;
                    path.clear();
                    wrapped = false;
                    value = false;
                }
            }
            '#' => {
                found.push((index..line.len(), Part::Comment));
                let state = State {
                    quote: None,
                    inside: false,
                    first: None,
                    path: Vec::new(),
                };
                return (found, state);
            }
            '$' => {
                chars.next();
                let name = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | ':' | '?');
                while chars.next_if(|&(_, ch)| name(ch)).is_some() {}
                let end = chars.peek().map_or(line.len(), |&(index, _)| index);
                found.push((index..end, Part::Variable));
                first = first && (index == assigned || std::mem::take(&mut value));
            }
            _ => {
                escaped_end = false;
                while let Some((_, ch)) = chars.next_if(|&(_, ch)| {
                    !matches!(
                        ch,
                        ' ' | '\t'
                            | '\''
                            | '"'
                            | ';'
                            | '|'
                            | '&'
                            | '('
                            | ')'
                            | '{'
                            | '}'
                            | '<'
                            | '>'
                            | '$'
                    )
                }) {
                    if ch == escape {
                        escaped_end = chars.next().is_none();
                    }
                }
                let end = chars.peek().map_or(line.len(), |&(index, _)| index);
                let word = &line[index..end];
                if first && wrapped && word.starts_with('-') {
                    // Of the program that runs the command.
                    found.push((index..end, Part::Option));
                    value =
                        completion::wrapper(&command).is_some_and(|values| values.contains(&word));
                } else if escaped_end && word.len() == 1 {
                    // Only what joins it to the next line.
                } else if first && std::mem::take(&mut value) {
                    // The value of that option.
                } else if first && completion::is_assignment(word, shell) {
                    found.push((index..end, Part::Variable));
                    assigned = end;
                } else if first && completion::wrapper(word).is_some() {
                    found.push((index..end, Part::Command));
                    command = word.to_owned();
                    wrapped = true;
                } else if first {
                    first = false;
                    node = specs.find(word, ignore_case);
                    path = vec![word.to_owned()];
                    found.push((index..end, Part::Command));
                } else if word.len() > 1 && word.starts_with('-') {
                    found.push((index..end, Part::Option));
                } else if let Some(next) = node.and_then(|node| subcommand(node, word)) {
                    node = Some(next);
                    path.push(word.to_owned());
                    found.push((index..end, Part::Subcommand));
                }
            }
        }
    }
    if quote.is_some() && start < line.len() {
        found.push((start..line.len(), Part::Text));
    }
    let inside = quote.is_some() || escaped_end;
    let state = State {
        quote,
        inside,
        first: (inside && first).then_some(command),
        path: if inside { path } else { Vec::new() },
    };
    (found, state)
}

fn subcommand<'a>(node: &'a Command, word: &str) -> Option<&'a Command> {
    node.subcommands
        .iter()
        .find(|command| command.name == word || command.aliases.iter().any(|name| name == word))
}

/// What colouring a command needs.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The shell it is written for.
    pub shell: Shell,
    /// The specifications, for the subcommands.
    pub specs: Arc<Specs>,
    /// The colours.
    pub colors: [Color; 5],
}

impl Settings {
    /// The settings for `shell`, with the colours of `palette`.
    pub fn new(shell: Shell, specs: Arc<Specs>, palette: &Palette) -> Self {
        let muted = crate::ui::Style::from(palette).muted;
        Self {
            shell,
            specs,
            colors: [
                palette.ansi[4],
                palette.ansi[6],
                palette.ansi[2],
                palette.ansi[5],
                muted,
            ],
        }
    }

    fn color(&self, part: Part) -> Color {
        let [command, option, text, variable, muted] = self.colors;
        match part {
            Part::Command | Part::Subcommand => command,
            Part::Option => option,
            Part::Text => text,
            Part::Variable => variable,
            Part::Operator | Part::Comment => muted,
        }
    }
}

impl PartialEq for Settings {
    fn eq(&self, other: &Self) -> bool {
        self.shell == other.shell
            && Arc::ptr_eq(&self.specs, &other.specs)
            && self.colors == other.colors
    }
}

/// Colours the editor's lines, from the first that changed on.
pub struct Colors {
    settings: Settings,
    /// The state before each line already coloured.
    before: Vec<State>,
    line: usize,
}

impl Highlighter for Colors {
    type Settings = Settings;
    type Highlight = Color;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Color)>;

    fn new(settings: &Settings) -> Self {
        Self {
            settings: settings.clone(),
            before: vec![State::default()],
            line: 0,
        }
    }

    fn update(&mut self, settings: &Settings) {
        self.settings = settings.clone();
        self.change_line(0);
    }

    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line);
        self.before.truncate(self.line + 1);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let before = self.before.get(self.line).cloned().unwrap_or_default();
        let (found, after) = if line.len() <= MAX_LINE {
            parts(line, self.settings.shell, &self.settings.specs, before)
        } else {
            (Vec::new(), State::default())
        };
        self.line += 1;
        if self.before.len() == self.line && self.line < MAX_LINES {
            self.before.push(after);
        }
        let color = |(range, part)| (range, self.settings.color(part));
        found.into_iter().map(color).collect::<Vec<_>>().into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

/// How a coloured piece is drawn.
pub fn format(color: &Color, _theme: &iced::Theme) -> highlighter::Format<iced::Font> {
    highlighter::Format {
        color: Some(*color),
        font: None,
    }
}

/// What is suggested to follow `line`: the rest of the newest command that
/// starts like it, or else of the only word its specification offers.
pub fn suggestion(line: &str, history: &History, shell: Shell, specs: &Specs) -> Option<String> {
    if line.trim().is_empty() || line.len() > MAX_LINE || line.starts_with(' ') {
        return None;
    }
    let usable = |rest: &str| {
        let mut chars = rest.chars();
        !rest.trim().is_empty()
            && rest.chars().take(MAX_SUGGESTION + 1).count() <= MAX_SUGGESTION
            && !chars.any(|ch| ch.is_control() || completion::is_deceptive(ch) || ch == '\u{a0}')
    };
    history
        .newest_first(Some(shell))
        .take(MAX_HISTORY)
        .filter_map(|command| command.strip_prefix(line))
        .find(|rest| usable(rest))
        .map(str::to_owned)
        .or_else(|| from_specs(line, shell, specs).filter(|rest| usable(rest)))
}

fn from_specs(line: &str, shell: Shell, specs: &Specs) -> Option<String> {
    let words = completion::words_before(line, line.len(), shell);
    let words = &words[completion::command_start(&words, shell)..];
    let (current, name) = (words.last()?, words.first()?);
    let ignore_case = cfg!(windows) || cfg!(target_os = "macos");
    // Only the word being written, as it is written.
    let typed = line.get(current.start..)?;
    if words.len() < 2 || typed.is_empty() || typed != current.value {
        return None;
    }
    let spec = specs.find(&name.value, ignore_case)?;
    let request = PathRequest {
        line: 0,
        word: current.clone(),
        cursor: line.len(),
        shell,
        ignore_case: false,
        separator: '/',
    };
    let candidates = specs::suggest(spec, words, &request).candidates;
    let mut rests = candidates
        .iter()
        .filter_map(|candidate| candidate.text.strip_prefix(typed))
        .filter(|rest| !rest.is_empty());
    let rest = rests.next()?;
    rests.next().is_none().then(|| rest.trim_end().to_owned())
}

/// The first word of a suggestion, with the spaces before it.
pub fn first_word(rest: &str) -> &str {
    let word = rest.trim_start();
    let spaces = rest.len() - word.len();
    let end = word.find(char::is_whitespace).unwrap_or(word.len());
    &rest[..spaces + end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn specs() -> Arc<Specs> {
        Specs::new(Vec::new())
    }

    fn pieces(line: &str, shell: Shell) -> Vec<(&str, Part)> {
        let (found, _) = parts(line, shell, &specs(), State::default());
        found
            .into_iter()
            .map(|(range, part)| (&line[range], part))
            .collect()
    }

    #[test]
    fn the_pieces_of_a_command_are_told_apart() {
        use Part as P;
        assert_eq!(
            pieces("git commit -m \"a b\" $HOME | wc -l # end", Shell::Bash),
            [
                ("git", P::Command),
                ("commit", P::Subcommand),
                ("-m", P::Option),
                ("\"a b\"", P::Text),
                ("$HOME", P::Variable),
                ("|", P::Operator),
                ("wc", P::Command),
                ("-l", P::Option),
                ("# end", P::Comment),
            ]
        );
        // Only subcommands the specification knows, and paths are plain.
        assert_eq!(
            pieces("git nonsense src/main.rs", Shell::Bash),
            [("git", P::Command)]
        );
        assert_eq!(
            pieces("echo \"a `\" b\"", Shell::PowerShell),
            [("echo", P::Command), ("\"a `\" b\"", P::Text)]
        );
    }

    #[test]
    fn what_surrounds_a_command_is_coloured_as_what_it_is() {
        use Part::{Command, Option, Subcommand, Text, Variable};
        assert_eq!(
            pieces("A=1 B='x' sudo -u root git commit -m", Shell::Bash),
            [
                ("A=1", Variable),
                ("B=", Variable),
                ("'x'", Text),
                ("sudo", Command),
                ("-u", Option),
                ("git", Command),
                ("commit", Subcommand),
                ("-m", Option),
            ]
        );
        assert_eq!(pieces("A=1 git", Shell::PowerShell)[0], ("A=1", Command));
        // On the next line of the same command.
        let specs = specs();
        let (_, state) = parts("git \\", Shell::Bash, &specs, State::default());
        let (found, _) = parts("  commit -m", Shell::Bash, &specs, state.clone());
        assert_eq!(found, [(2..8, Subcommand), (9..11, Option)]);
        let (_, state) = parts("  remote \\", Shell::Bash, &specs, state);
        let (found, _) = parts("  add", Shell::Bash, &specs, state);
        assert_eq!(found, vec![(2..5, Subcommand)]);
    }

    #[test]
    fn a_command_still_to_come_is_coloured_in_the_next_line() {
        use Part::{Command, Operator, Option, Subcommand, Text};
        let specs = specs();
        let next = |first: &str, second: &str| {
            let (_, state) = parts(first, Shell::Bash, &specs, State::default());
            parts(second, Shell::Bash, &specs, state).0
        };
        assert_eq!(
            next("sudo \\", "git commit"),
            [(0..3, Command), (4..10, Subcommand)]
        );
        assert_eq!(
            next("A=1 \\", "git commit"),
            [(0..3, Command), (4..10, Subcommand)]
        );
        assert_eq!(
            next("sudo -u root \\", "-n git"),
            [(0..2, Option), (3..6, Command)]
        );
        assert_eq!(next("git \\", "commit"), vec![(0..6, Subcommand)]);
        assert_eq!(
            pieces("sudo -u 'root' git", Shell::Bash),
            [
                ("sudo", Command),
                ("-u", Option),
                ("'root'", Text),
                ("git", Command)
            ]
        );
        assert_eq!(
            pieces("sudo -u; git", Shell::Bash),
            [
                ("sudo", Command),
                ("-u", Option),
                (";", Operator),
                ("git", Command)
            ]
        );
    }

    #[test]
    fn a_quote_goes_on_in_the_next_line() {
        let specs = specs();
        let (found, state) = parts("echo 'one", Shell::Bash, &specs, State::default());
        assert_eq!(found, [(0..4, Part::Command), (5..9, Part::Text)]);
        let (found, state) = parts("two' -x", Shell::Bash, &specs, state);
        assert_eq!(found, [(0..4, Part::Text), (5..7, Part::Option)]);
        assert_eq!(state, State::default());
    }

    #[test]
    fn the_newest_command_that_starts_alike_is_suggested() {
        let mut history = History::default();
        for command in [
            "git status",
            "git stash\npop",
            "cargo test -q",
            "cargo test",
        ] {
            history.push(command);
        }
        let suggest = |line: &str| suggestion(line, &history, Shell::Bash, &specs());
        assert_eq!(suggest("cargo te").as_deref(), Some("st"));
        assert_eq!(suggest("cargo test").as_deref(), Some(" -q"));
        // Not one of several lines, which would run at once.
        assert_eq!(suggest("git st").as_deref(), Some("atus"));
        assert_eq!(suggest(""), None);
        assert_eq!(suggest(" cargo"), None);
        assert_eq!(suggest("nothing"), None);
    }

    #[test]
    fn hidden_characters_are_never_suggested() {
        let mut history = History::default();
        history.push("ls \u{202e}txt");
        history.push("ls \u{1b}[2J");
        assert_eq!(suggestion("ls", &history, Shell::Bash, &specs()), None);
    }

    #[test]
    fn a_specification_suggests_when_it_offers_one_word() {
        let history = History::default();
        let suggest = |line: &str| suggestion(line, &history, Shell::Bash, &specs());
        assert_eq!(suggest("git comm").as_deref(), Some("it"));
        assert_eq!(suggest("git "), None);
        assert_eq!(suggest("unknown comm"), None);
    }

    #[test]
    fn a_suggestion_can_be_taken_word_by_word() {
        assert_eq!(first_word(" test -q"), " test");
        assert_eq!(first_word("it -m x"), "it");
        assert_eq!(first_word("it"), "it");
        assert_eq!(first_word("  "), "  ");
    }

    proptest! {
        #[test]
        fn any_line_is_cut_in_order_at_characters(
            line in "[-a-z'\"`\\\\$#|&;<>(){} \tñ漢]{0,60}",
            shell in prop_oneof![Just(Shell::Bash), Just(Shell::PowerShell), Just(Shell::Fish)],
            quote in prop_oneof![Just(None), Just(Some('"')), Just(Some('\''))],
        ) {
            let before = State { quote, inside: quote.is_some(), first: None, path: Vec::new() };
            let (found, _) = parts(&line, shell, &Specs::default(), before);
            let mut last = 0;
            for (range, _) in found {
                prop_assert!(range.start >= last && range.start < range.end, "{range:?}");
                prop_assert!(line.get(range.clone()).is_some(), "{range:?}");
                last = range.end;
            }
        }
    }
}
