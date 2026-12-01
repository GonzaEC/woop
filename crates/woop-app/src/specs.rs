//! Completions from command specifications (ADR 0024): subcommands,
//! options and the kind of value each argument takes.

use std::sync::Arc;

use woop_config::spec::{Arg, Command, Opt};

use crate::completion::{Candidate, Kind, PathRequest, Word};

/// The specifications in effect: the user's first, so that they replace
/// bundled ones with the same name.
#[derive(Debug, Default)]
pub struct Specs {
    user: Vec<Command>,
    /// Parsed once and shared, so reading the user's files again does not
    /// parse these again. Empty until the first specifications are loaded
    /// off the interface thread.
    bundled: Arc<[Command]>,
    /// What went wrong when reading the user's files.
    errors: Vec<String>,
}

impl Specs {
    /// The user's specifications followed by the bundled ones. Parses the
    /// bundled ones the first time: call it off the interface thread.
    pub fn new(user: Vec<Command>) -> Arc<Self> {
        Self::with_errors(user, &[])
    }

    /// The specification for the command named by `word` (a path or a
    /// name with `.exe` and the like also match), if any. `ignore_case`
    /// for platforms whose command names ignore case.
    pub fn find(&self, word: &str, ignore_case: bool) -> Option<&Command> {
        let name = command_name(word);
        self.user.iter().chain(self.bundled.iter()).find(|command| {
            std::iter::once(&command.name)
                .chain(&command.aliases)
                .any(|known| {
                    if ignore_case {
                        known.eq_ignore_ascii_case(name)
                    } else {
                        known == name
                    }
                })
        })
    }
}

/// Where a specification comes from, and whether it is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// It comes with Woop.
    Included,
    /// It is the user's.
    Yours,
    /// It is the user's, in the place of one that comes with Woop.
    Replaces,
    /// It is not used: an earlier one has its name.
    Unused,
}

impl Source {
    /// How it is shown.
    pub fn label(self) -> &'static str {
        match self {
            Self::Included => "Included",
            Self::Yours => "Yours",
            Self::Replaces => "Yours, in place of the included one",
            Self::Unused => "Not used: another has its name",
        }
    }
}

/// Most errors kept, and most characters of each: they may quote a file.
const MAX_ERRORS: usize = 20;
const MAX_ERROR_CHARS: usize = 300;

/// An error about a file, as one line without characters that make it read
/// differently.
fn error_line(error: &str) -> String {
    let line = error.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars()
        .filter(|&ch| !woop_config::spec::is_deceptive(ch))
        .take(MAX_ERROR_CHARS)
        .collect()
}

impl Specs {
    /// The same, with what went wrong when reading the user's files.
    pub fn with_errors(user: Vec<Command>, errors: &[String]) -> Arc<Self> {
        let shown = errors.iter().take(MAX_ERRORS);
        let mut lines: Vec<String> = shown.map(|error| error_line(error)).collect();
        if errors.len() > MAX_ERRORS {
            lines.push(format!("And {} more", errors.len() - MAX_ERRORS));
        }
        Arc::new(Self {
            user,
            bundled: woop_config::spec::bundled(),
            errors: lines,
        })
    }

    /// What went wrong when reading the user's files, a line for each.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Every specification and where it comes from, in the order they are
    /// looked for. One is used by the names no earlier one has.
    pub fn list(&self) -> Vec<(&Command, Source)> {
        let names = |command: &'_ Command| -> Vec<String> {
            std::iter::once(&command.name)
                .chain(&command.aliases)
                .cloned()
                .collect()
        };
        let mut known: std::collections::HashSet<String> = std::collections::HashSet::new();
        let included: std::collections::HashSet<&str> = self
            .bundled
            .iter()
            .map(|command| command.name.as_str())
            .collect();
        let user = self.user.iter().map(|command| (command, true));
        let bundled = self.bundled.iter().map(|command| (command, false));
        user.chain(bundled)
            .map(|(command, yours)| {
                let mut used = false;
                for name in names(command) {
                    used |= known.insert(name);
                }
                let source = match (used, yours) {
                    (false, _) => Source::Unused,
                    (true, false) => Source::Included,
                    (true, true) if included.contains(command.name.as_str()) => Source::Replaces,
                    (true, true) => Source::Yours,
                };
                (command, source)
            })
            .collect()
    }
}

/// The command's name in `word`, without a directory or a Windows program
/// extension.
pub(crate) fn command_name(word: &str) -> &str {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    for extension in [".exe", ".cmd", ".bat", ".com"] {
        if file.len() > extension.len()
            && file.is_char_boundary(file.len() - extension.len())
            && file[file.len() - extension.len()..].eq_ignore_ascii_case(extension)
        {
            return &file[..file.len() - extension.len()];
        }
    }
    file
}

/// What a specification offers for the word at the cursor.
#[derive(Debug, Default)]
pub struct Suggestion {
    /// Completions known without reading anything.
    pub candidates: Vec<Candidate>,
    /// A kind of value that must be read from files (paths, git refs, SSH
    /// hosts) to complete the word.
    pub lookup: Option<Arg>,
    /// What is completed, if it is only part of the word.
    pub request: Option<PathRequest>,
}

/// Completes the last of `words` (the command's words up to the cursor,
/// the first being its name) with `spec`. `request` describes that word.
pub fn suggest(spec: &Command, words: &[Word], request: &PathRequest) -> Suggestion {
    let words = &words[crate::completion::command_start(words, request.shell)..];
    let Some((current, done)) = words.split_last() else {
        return Suggestion::default();
    };
    let mut node = spec;
    let mut globals: Vec<&Opt> = spec.options.iter().filter(|option| option.global).collect();
    // Positional arguments of the current command so far.
    let mut positionals = 0_usize;
    let mut expecting: Option<&Arg> = None;
    let mut options_ended = false;
    // After an option that is not known: what follows may be its value.
    let mut after_unknown = false;
    for (index, word) in done.iter().enumerate().skip(1) {
        let value = word.value.as_str();
        if expecting.take().is_some() {
            continue;
        }
        let may_be_value = std::mem::take(&mut after_unknown);
        // A toolchain, for cargo and rustup.
        if index == 1 && value.len() > 1 && value.starts_with('+') {
            continue;
        }
        if !options_ended && value == "--" {
            options_ended = true;
            continue;
        }
        if options_ended {
            positionals += 1;
            continue;
        }
        if value.len() > 1 && value.starts_with('-') {
            let (name, inline) = match value.split_once('=') {
                Some((name, _)) => (name, true),
                None => (value, false),
            };
            match find_option(node, &globals, name) {
                Some(option) if !inline => expecting = option.args.as_ref(),
                Some(_) => {}
                None => after_unknown = !inline,
            }
            continue;
        }
        if positionals == 0
            && let Some(sub) = node.subcommands.iter().find(|sub| sub.is_named(value))
        {
            node = sub;
            globals.extend(sub.options.iter().filter(|option| option.global));
            continue;
        }
        if may_be_value && positionals == 0 && !node.subcommands.is_empty() {
            continue;
        }
        positionals += 1;
    }

    let prefix = current.value.as_str();
    if let Some(arg) = expecting {
        return for_arg(arg, request);
    }
    // After `--`, arguments are what most commands take there: paths
    // (`git checkout -- <file>`).
    if options_ended {
        return for_arg(&Arg::Path, request);
    }
    // The value of an option written with it, if it is written as it is.
    if let Some((name, value)) = prefix.split_once('=')
        && name.starts_with("--")
        && let Some(arg) = find_option(node, &globals, name).and_then(|option| option.args.as_ref())
        && request.cursor.checked_sub(request.word.start) == Some(prefix.len())
    {
        let mut inside = request.clone();
        inside.word.start += name.len() + 1;
        inside.word.value = value.to_owned();
        inside.word.tilde = false;
        let mut suggestion = for_arg(arg, &inside);
        suggestion.request = Some(inside);
        return suggestion;
    }
    if prefix.starts_with('-') {
        return Suggestion {
            candidates: options(node, &globals, request),
            lookup: None,
            request: None,
        };
    }
    let arg = if positionals == 0 {
        node.args.as_ref()
    } else {
        node.rest.as_ref().or(node.args.as_ref())
    };
    let mut suggestion = arg.map_or_else(Suggestion::default, |arg| for_arg(arg, request));
    if positionals == 0 {
        let subcommands = node.subcommands.iter().filter_map(|sub| {
            let name = std::iter::once(&sub.name)
                .chain(&sub.aliases)
                .find(|name| name.starts_with(prefix))?;
            Some(request.candidate(Kind::Subcommand, name, name, &sub.description))
        });
        let mut candidates: Vec<Candidate> = subcommands.collect();
        candidates.append(&mut suggestion.candidates);
        suggestion.candidates = candidates;
    }
    suggestion
}

/// The option of `node`, or a global one of a command above it, named
/// `name`.
fn find_option<'a>(node: &'a Command, globals: &[&'a Opt], name: &str) -> Option<&'a Opt> {
    node.options
        .iter()
        .chain(globals.iter().copied())
        .find(|option| option.names.iter().any(|known| known == name))
}

/// Options whose names start with what was typed: long names after `--`,
/// otherwise the first name that matches. Each option is offered once.
fn options(node: &Command, globals: &[&Opt], request: &PathRequest) -> Vec<Candidate> {
    let prefix = request.word.value.as_str();
    let mut taken = std::collections::HashSet::new();
    node.options
        .iter()
        .chain(globals.iter().copied())
        .filter_map(|option| {
            // Those of an earlier option mean that one.
            let names: Vec<&str> = option
                .names
                .iter()
                .map(String::as_str)
                .filter(|name| !taken.contains(name))
                .collect();
            taken.extend(names.iter().copied());
            let name = names
                .iter()
                .filter(|name| !prefix.starts_with("--") || name.starts_with("--"))
                .find(|name| name.starts_with(prefix))?;
            let label = names.join(", ");
            Some(request.candidate(Kind::Option, &label, name, &option.description))
        })
        .collect()
}

/// What completes an argument of kind `arg`.
fn for_arg(arg: &Arg, request: &PathRequest) -> Suggestion {
    match arg {
        Arg::Text => Suggestion::default(),
        Arg::Values(values) => Suggestion {
            candidates: values
                .iter()
                .filter(|value| value.starts_with(request.word.value.as_str()))
                .map(|value| request.candidate(Kind::Value, value, value, ""))
                .collect(),
            lookup: None,
            request: None,
        },
        other => Suggestion {
            candidates: Vec::new(),
            lookup: Some(other.clone()),
            request: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::completion::{Span, words_before};
    use woop_term::shell_integration::Shell;

    #[test]
    fn every_specification_says_where_it_comes_from() {
        let named = |name: &str, aliases: &[&str]| Command {
            name: name.to_owned(),
            aliases: aliases.iter().map(|&alias| alias.to_owned()).collect(),
            ..Command::default()
        };
        let user = vec![
            named("deploy", &["d"]),
            named("git", &[]),
            named("deploy", &[]),
            named("d", &["dd"]),
        ];
        let specs = Specs::with_errors(user, &[]);
        let list = specs.list();
        let sources: Vec<_> = list[..4].iter().map(|&(_, source)| source).collect();
        assert_eq!(
            sources,
            [
                Source::Yours,
                Source::Replaces,
                Source::Unused,
                // Still found by its other name.
                Source::Yours
            ]
        );
        let git = list[4..].iter().find(|(command, _)| command.name == "git");
        assert_eq!(git.expect("included").1, Source::Unused);
        let cargo = list.iter().find(|(command, _)| command.name == "cargo");
        assert_eq!(cargo.expect("included").1, Source::Included);
        // As the completion does.
        for (command, source) in list {
            let found = specs.find(&command.name, false).expect("found");
            if matches!(source, Source::Included | Source::Replaces) {
                assert!(std::ptr::eq(found, command), "{}", command.name);
            }
        }
    }

    #[test]
    fn errors_are_one_line_each_bounded_and_clean() {
        let errors: Vec<String> = (0..50)
            .map(|i| format!("file{i}.toml:\n  | bad\u{202e} {}", "x".repeat(2_000)))
            .collect();
        let specs = Specs::with_errors(Vec::new(), &errors);
        assert_eq!(specs.errors().len(), MAX_ERRORS + 1);
        assert_eq!(specs.errors()[MAX_ERRORS], "And 30 more");
        for line in specs.errors() {
            assert!(line.chars().count() <= MAX_ERROR_CHARS);
            assert!(!line.contains(['\n', '\u{202e}']));
        }
        assert!(specs.errors()[0].starts_with("file0.toml: | bad xx"));
    }

    fn spec() -> Command {
        woop_config::spec::parse(
            r#"
            name = "tool"
            options = [
              { names = ["-C"], args = "directory" },
              { names = ["-v", "--verbose"], description = "Talk more", global = true },
            ]

            [[subcommands]]
            name = "pick"
            aliases = ["p"]
            description = "Pick one"
            args = ["apple", "apricot", "banana"]
            options = [
              { names = ["-m", "--message"], args = "text" },
              { names = ["--color"], args = ["auto", "never"] },
              { names = ["-b", "--branch"], args = "git-branch" },
            ]

            [[subcommands]]
            name = "push"
            args = "git-remote"
            rest = "git-branch"

            [[subcommands]]
            name = "copy"
            args = "path"
            "#,
        )
        .expect("valid")
    }

    #[test]
    fn what_surrounds_a_command_does_not_hide_its_arguments() {
        let specs = Specs::new(Vec::new());
        let shown = |line: &str| -> Vec<(String, Span)> {
            let words = words_before(line, line.len(), Shell::Bash);
            let start = crate::completion::command_start(&words, Shell::Bash);
            let spec = specs.find(&words[start].value, false).expect("known");
            let request = PathRequest {
                line: 0,
                cursor: line.len(),
                word: words.last().expect("word").clone(),
                shell: Shell::Bash,
                ignore_case: false,
                separator: '/',
            };
            let found = suggest(spec, &words, &request).candidates;
            found.into_iter().map(|one| (one.label, one.span)).collect()
        };
        let offers = |line: &str, name: &str| shown(line).iter().any(|(label, _)| label == name);
        for line in [
            "git comm",
            "A=1 sudo -u me git comm",
            "git --not-known value comm",
            "git --not-known=value comm",
        ] {
            assert!(offers(line, "commit"), "{line}");
        }
        for line in ["cargo bui", "cargo +nightly bui"] {
            assert!(offers(line, "build"), "{line}");
        }
        assert!(!offers("git value comm", "commit"));
        // The value of an option written with it: only that is replaced.
        let line = "cargo build --color=al";
        let found = shown(line);
        let start = line.find('=').expect("there") + 1;
        let end = line.len();
        assert!(!found.is_empty(), "values");
        for (label, span) in found {
            assert!(label.starts_with("al"), "{label}");
            assert_eq!(
                span,
                Span::Word {
                    line: 0,
                    start,
                    end
                }
            );
        }
        // Written with quotes, its place is not known.
        assert!(shown("cargo build '--color=al").is_empty());
    }

    #[test]
    fn an_option_hides_only_the_names_it_takes() {
        let spec = woop_config::spec::parse(
            r#"
            name = "gh"
            options = [{ names = ["-h", "--help"], description = "Help", global = true }]
            [[subcommands]]
            name = "login"
            options = [{ names = ["-h", "--hostname"], description = "Host", args = "text" }]
            "#,
        )
        .expect("valid");
        let shown = |line: &str| -> Vec<String> {
            let words = words_before(line, line.len(), Shell::Bash);
            let word = words.last().expect("word").clone();
            let request = PathRequest {
                line: 0,
                cursor: line.len(),
                word,
                shell: Shell::Bash,
                ignore_case: false,
                separator: '/',
            };
            let mut found = suggest(&spec, &words, &request).candidates;
            found.drain(..).map(|candidate| candidate.label).collect()
        };
        assert_eq!(shown("gh login -"), ["-h, --hostname", "--help"]);
        assert_eq!(shown("gh login --he"), ["--help"]);
        assert_eq!(shown("gh login -h"), ["-h, --hostname"]);
    }

    fn complete(line: &str) -> Suggestion {
        let words = words_before(line, line.len(), Shell::Bash);
        let request = PathRequest {
            line: 0,
            word: words.last().cloned().expect("a word"),
            cursor: line.len(),
            shell: Shell::Bash,
            ignore_case: false,
            separator: '/',
        };
        suggest(&spec(), &words, &request)
    }

    fn texts(suggestion: &Suggestion) -> Vec<&str> {
        suggestion
            .candidates
            .iter()
            .map(|c| c.text.as_str())
            .collect()
    }

    #[test]
    fn subcommands_complete_after_the_command() {
        assert_eq!(texts(&complete("tool p")), ["pick", "push"]);
        let all = complete("tool ");
        assert_eq!(texts(&all), ["pick", "push", "copy"]);
        assert_eq!(all.candidates[0].kind, Kind::Subcommand);
        assert_eq!(all.candidates[0].description, "Pick one");
        assert!(complete("tool x").candidates.is_empty());
    }

    #[test]
    fn arguments_follow_the_subcommand_and_its_aliases() {
        assert_eq!(texts(&complete("tool pick ap")), ["apple", "apricot"]);
        assert_eq!(texts(&complete("tool p b")), ["banana"]);
        assert_eq!(complete("tool push ").lookup, Some(Arg::GitRemote));
        assert_eq!(complete("tool copy src/").lookup, Some(Arg::Path));
        // Global options before the subcommand do not get in the way.
        assert_eq!(texts(&complete("tool -v pick ba")), ["banana"]);
        // An option's value is skipped.
        assert_eq!(texts(&complete("tool -C /tmp pick ba")), ["banana"]);
        assert_eq!(texts(&complete("tool pick -m 'a b' ba")), ["banana"]);
    }

    #[test]
    fn options_complete_after_a_dash_including_global_ones() {
        let found = complete("tool pick -");
        assert_eq!(texts(&found), ["-m", "--color", "-b", "-v"]);
        assert_eq!(found.candidates[3].label, "-v, --verbose");
        assert_eq!(found.candidates[3].description, "Talk more");
        assert_eq!(
            texts(&complete("tool pick --")),
            ["--message", "--color", "--branch", "--verbose"]
        );
        assert_eq!(texts(&complete("tool pick --c")), ["--color"]);
        // Options of the top level do not apply after a subcommand, unless global.
        assert!(!texts(&complete("tool pick -")).contains(&"-C"));
    }

    #[test]
    fn option_values_complete_after_the_option() {
        assert_eq!(texts(&complete("tool pick --color ")), ["auto", "never"]);
        assert!(complete("tool pick -m ").candidates.is_empty());
        assert_eq!(complete("tool pick -b ").lookup, Some(Arg::GitBranch));
        assert_eq!(complete("tool -C ").lookup, Some(Arg::Directory));
        // A value given with `=` is complete.
        assert_eq!(texts(&complete("tool pick --color=auto ba")), ["banana"]);
    }

    #[test]
    fn after_a_positional_argument_or_double_dash() {
        // Subcommands are only offered before positional arguments.
        assert_eq!(texts(&complete("tool pick apple a")), ["apple", "apricot"]);
        assert!(texts(&complete("tool copy x p")).is_empty());
        // After `--`, words starting with `-` are arguments.
        assert_eq!(complete("tool copy -- -").lookup, Some(Arg::Path));
        // After `--`, paths whatever the arguments were before.
        assert_eq!(complete("tool pick -- ap").lookup, Some(Arg::Path));
        assert!(complete("tool pick -- ap").candidates.is_empty());
    }

    #[test]
    fn later_arguments_follow_rest() {
        assert_eq!(complete("tool push ").lookup, Some(Arg::GitRemote));
        assert_eq!(complete("tool push origin ").lookup, Some(Arg::GitBranch));
        assert_eq!(
            complete("tool push origin main ").lookup,
            Some(Arg::GitBranch)
        );
        // An option between them does not count as an argument.
        assert_eq!(
            complete("tool push -v origin ").lookup,
            Some(Arg::GitBranch)
        );
        // Without `rest`, the first kind repeats.
        assert_eq!(complete("tool copy a b ").lookup, Some(Arg::Path));
    }

    #[test]
    fn commands_are_found_by_name_path_or_extension() {
        let specs = Specs::new(vec![spec()]);
        assert!(specs.find("tool", false).is_some());
        assert!(specs.find("/usr/bin/tool", false).is_some());
        assert!(specs.find(r"C:\bin\tool.exe", false).is_some());
        assert!(specs.find("Tool.EXE", true).is_some());
        assert!(specs.find("Tool", false).is_none());
        assert!(specs.find("git", false).is_some(), "bundled");
        assert!(specs.find("pip3", false).is_some(), "by alias");
        assert!(specs.find("nothing", false).is_none());
    }

    #[test]
    fn user_specifications_replace_bundled_ones() {
        let mine = woop_config::spec::parse("name = \"git\"\n[[subcommands]]\nname = \"mine\"")
            .expect("valid");
        let specs = Specs::new(vec![mine]);
        let git = specs.find("git", false).expect("git");
        assert_eq!(git.subcommands[0].name, "mine");
    }

    #[test]
    fn a_command_after_an_operator_is_read_on_its_own() {
        let words = words_before("cd x && tool pi", 15, Shell::Bash);
        let names: Vec<_> = words.iter().map(|word| word.value.as_str()).collect();
        assert_eq!(names, ["tool", "pi"]);
    }
}
