//! Where the programs of sessions are, looked for once and for a limited
//! time (ADR 0046): a directory of `PATH` may be on a drive that does not
//! answer.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use woop_config::Agent;
use woop_term::ShellCommand;

use crate::bounded;

/// How long the window waits for a program to be found.
const LIMIT: Duration = Duration::from_secs(1);

/// How long after a search took too long no other is tried.
const PAUSE: Duration = Duration::from_secs(10);

/// What a search gave: `None` if it took too long.
type Answer<T> = Option<Option<T>>;

/// The programs found since the configuration was read.
#[derive(Debug, Default)]
pub struct Programs {
    found: HashMap<OsString, PathBuf>,
    default: Option<ShellCommand>,
    /// When the search for each last took too long; the usual shell has no
    /// name.
    slow: HashMap<OsString, Instant>,
}

impl Programs {
    /// Forgets them: each is looked for again.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Forgets `program`, which did not start.
    pub fn forget_one(&mut self, program: &OsStr) {
        self.found.remove(program);
        self.found.retain(|_, path| path.as_os_str() != program);
        if self
            .default
            .as_ref()
            .is_some_and(|shell| shell.program == program)
        {
            self.default = None;
        }
    }

    /// Looks for something, unless that search just took too long: with
    /// a drive that does not answer, each session would wait again.
    fn search<T>(
        &mut self,
        name: &OsStr,
        now: Instant,
        find: impl FnOnce() -> Answer<T>,
    ) -> Answer<T> {
        if self
            .slow
            .get(name)
            .is_some_and(|&slow| now.saturating_duration_since(slow) < PAUSE)
        {
            return None;
        }
        let answer = find();
        if answer.is_none() {
            self.slow.insert(name.to_owned(), now);
        } else {
            self.slow.remove(name);
        }
        answer
    }

    /// `command` with its program by its full path, or why not.
    pub fn resolve(&mut self, command: ShellCommand) -> Result<ShellCommand, String> {
        self.resolve_with(command, Instant::now(), |program| {
            let program = program.to_owned();
            bounded::within(&bounded::PROGRAMS, LIMIT, move || {
                woop_term::find_program(&program)
            })
        })
    }

    /// [`Programs::resolve`] with the time and what looks for a program.
    fn resolve_with(
        &mut self,
        mut command: ShellCommand,
        now: Instant,
        find: impl FnOnce(&str) -> Answer<PathBuf>,
    ) -> Result<ShellCommand, String> {
        // On Windows a full path without an extension is looked for too: what
        // it is decides whether it is a shell.
        let path = Path::new(&command.program);
        if path.is_absolute() && (!cfg!(windows) || path.extension().is_some()) {
            return Ok(command);
        }
        if let Some(path) = self.found.get(&command.program) {
            command.program = path.clone().into();
            return Ok(command);
        }
        let shown = command.program.to_string_lossy().into_owned();
        let answer = match command.program.to_str() {
            Some(program) => self.search(OsStr::new(&program), now, || find(program)),
            None => Some(None),
        };
        let path = match answer {
            Some(Some(path)) => path,
            Some(None) => return Err(format!("`{shown}` was not found")),
            None => return Err(format!("looking for `{shown}` took too long")),
        };
        self.found.insert(command.program, path.clone());
        command.program = path.into();
        Ok(command)
    }

    /// The user's usual shell, or if it is not found in time the system's
    /// own, so that the window is never left without one; then also why.
    pub fn default_shell(&mut self) -> (ShellCommand, Option<String>) {
        self.default_shell_with(Instant::now(), || {
            bounded::within(&bounded::PROGRAMS, LIMIT, || {
                let mut command = ShellCommand::default_shell();
                let program = command.program.to_str()?;
                command.program = woop_term::find_program(program)?.into();
                Some(command)
            })
        })
    }

    fn default_shell_with(
        &mut self,
        now: Instant,
        find: impl FnOnce() -> Answer<ShellCommand>,
    ) -> (ShellCommand, Option<String>) {
        if let Some(known) = &self.default {
            return (known.clone(), None);
        }
        let why = match self.search(OsStr::new(""), now, find) {
            Some(Some(shell)) => {
                self.default = Some(shell.clone());
                return (shell, None);
            }
            Some(None) => "your usual shell was not found",
            None => "looking for your usual shell took too long",
        };
        // Not kept: it is looked for again for the next session.
        (system_shell(), Some(why.to_owned()))
    }
}

/// A shell every system of this kind has, without looking for it.
#[cfg(windows)]
fn system_shell() -> ShellCommand {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from);
    let root = root
        .filter(|root| root.is_absolute())
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    ShellCommand::new(root.join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")).arg("-NoLogo")
}

#[cfg(not(windows))]
fn system_shell() -> ShellCommand {
    ShellCommand::new("/bin/sh")
}

/// The agents that `find` finds, each with its program by its full path, so
/// that it is not looked for again when it starts. Blocks on the file
/// system: call it off the interface thread.
pub fn installed(agents: Vec<Agent>, find: impl Fn(&str) -> Option<PathBuf>) -> Vec<Agent> {
    agents
        .into_iter()
        .filter_map(|mut agent| {
            // A path that is not text stays as it was written.
            if let Ok(path) = find(&agent.program)?.into_os_string().into_string() {
                agent.program = path;
            }
            Some(agent)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> PathBuf {
        let root = if cfg!(windows) { "C:\\bin" } else { "/bin" };
        Path::new(root).join(name)
    }

    #[test]
    fn a_program_is_looked_for_once() {
        let now = Instant::now();
        let mut programs = Programs::default();
        let command = || ShellCommand::new("fish").arg("-l");
        let found = programs.resolve_with(command(), now, |name| {
            assert_eq!(name, "fish");
            Some(Some(path("fish.exe")))
        });
        let found = found.expect("found");
        assert_eq!(found.program, path("fish.exe").into_os_string());
        assert_eq!(found.args, command().args);
        let never = |_: &str| -> Answer<PathBuf> { panic!("looked for again") };
        let again = programs.resolve_with(command(), now, never).expect("known");
        assert_eq!(again.program, found.program);
        // A full path needs no looking.
        assert!(programs.resolve_with(found.clone(), now, never).is_ok());
        // It did not start: by its name or by its path, it is looked for.
        for program in [OsString::from("fish"), found.program] {
            programs.forget_one(&program);
            let gone = programs.resolve_with(command(), now, |_| Some(None));
            assert!(gone.expect_err("gone").contains("not found"));
            let back = programs.resolve_with(command(), now, |_| Some(Some(path("fish.exe"))));
            assert!(back.is_ok());
        }
    }

    /// What it is, and so whether it is a shell, is known only once found.
    #[cfg(windows)]
    #[test]
    fn a_full_path_without_an_extension_is_looked_for() {
        let mut programs = Programs::default();
        let command = ShellCommand::new(path("pwsh"));
        let found = programs.resolve_with(command, Instant::now(), |program| {
            assert_eq!(Path::new(program), path("pwsh"));
            Some(Some(path("pwsh.cmd")))
        });
        let program = found.expect("found").program;
        let shell = woop_term::shell_integration::Shell::detect(&program);
        assert_eq!(shell, None, "a batch file is no shell");
    }

    #[test]
    fn after_a_slow_search_the_window_does_not_wait_again_at_once() {
        let now = Instant::now();
        let mut programs = Programs::default();
        let sh = || ShellCommand::new("sh");
        let slow = programs.resolve_with(sh(), now, |_| None);
        assert!(slow.expect_err("slow").contains("too long"));
        let never = |_: &str| -> Answer<PathBuf> { panic!("waited again") };
        let soon = programs.resolve_with(sh(), now + PAUSE / 2, never);
        assert!(soon.expect_err("slow").contains("too long"));
        // The search for another says nothing about this one.
        let usual = ShellCommand::new(path("usual"));
        let other = programs.default_shell_with(now, || Some(Some(usual.clone())));
        assert_eq!(other, (usual, None));
        let mut programs = Programs::default();
        let (_, why) = programs.default_shell_with(now, || None);
        assert!(why.is_some());
        let found = programs.resolve_with(sh(), now, |_| Some(Some(path("sh"))));
        assert!(found.is_ok(), "the one that is needed");
        programs.forget_one(OsStr::new("sh"));
        let slow = programs.resolve_with(sh(), now, |_| None);
        assert!(slow.is_err());
        let (_, why) = programs.default_shell_with(now + PAUSE / 2, || panic!("waited again"));
        assert!(why.is_some());
        let later = programs.resolve_with(sh(), now + PAUSE, |_| Some(Some(path("sh"))));
        assert!(later.is_ok());
    }

    #[test]
    fn a_shell_in_place_of_the_usual_one_is_told_and_not_kept() {
        let now = Instant::now();
        for answer in [None, Some(None)] {
            let mut programs = Programs::default();
            let (shell, why) = programs.default_shell_with(now, || answer);
            assert_eq!(shell, system_shell());
            assert!(why.is_some());
            let usual = ShellCommand::new(path("usual"));
            let later = now + PAUSE;
            let found = programs.default_shell_with(later, || Some(Some(usual.clone())));
            assert_eq!(found, (usual.clone(), None));
            let known = programs.default_shell_with(later, || panic!("looked for again"));
            assert_eq!(known, (usual.clone(), None));
            programs.forget_one(&usual.program);
            let (_, why) = programs.default_shell_with(later, || Some(None));
            assert!(why.is_some(), "it did not start");
        }
    }

    #[test]
    fn there_is_always_a_shell_by_its_full_path() {
        let (shell, _) = Programs::default().default_shell();
        assert!(Path::new(&shell.program).is_absolute(), "{shell:?}");
        let shell = system_shell();
        assert!(Path::new(&shell.program).is_file(), "{shell:?}");
    }

    #[test]
    fn agents_are_started_from_where_they_were_found() {
        let agent = |name: &str| Agent {
            name: name.to_owned(),
            program: name.to_owned(),
            args: vec!["-x".to_owned()],
        };
        let all = vec![agent("one"), agent("missing"), agent("two")];
        let found = installed(all, |name| (name != "missing").then(|| path(name)));
        let programs: Vec<_> = found.iter().map(|agent| agent.program.clone()).collect();
        assert_eq!(
            programs,
            [path("one"), path("two")].map(|path| path.display().to_string())
        );
        assert_eq!(found[1].name, "two");
        assert_eq!(found[1].args, ["-x"]);
    }
}
