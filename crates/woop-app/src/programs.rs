//! Where the programs of sessions are, looked for once and for a limited
//! time (ADR 0046): a directory of `PATH` may be on a drive that does not
//! answer.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use woop_config::Agent;
use woop_term::ShellCommand;

use crate::bounded;

/// How long the window waits for a program to be found.
const LIMIT: Duration = Duration::from_secs(1);

/// The programs found since the configuration was read.
#[derive(Debug, Default)]
pub struct Programs {
    found: HashMap<OsString, PathBuf>,
    default: Option<ShellCommand>,
}

impl Programs {
    /// Forgets them: each is looked for again.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// `command` with its program by its full path, or why not.
    pub fn resolve(&mut self, command: ShellCommand) -> Result<ShellCommand, String> {
        self.resolve_with(command, |program| {
            let program = program.to_owned();
            bounded::within(LIMIT, move || woop_term::find_program(&program))
        })
    }

    /// [`Programs::resolve`] with what looks for a program: `None` if it
    /// took too long.
    fn resolve_with(
        &mut self,
        mut command: ShellCommand,
        find: impl FnOnce(&str) -> Option<Option<PathBuf>>,
    ) -> Result<ShellCommand, String> {
        if Path::new(&command.program).is_absolute() {
            return Ok(command);
        }
        if let Some(path) = self.found.get(&command.program) {
            command.program = path.clone().into();
            return Ok(command);
        }
        let shown = command.program.to_string_lossy().into_owned();
        let path = match command.program.to_str().map(find) {
            Some(Some(Some(path))) => path,
            Some(None) => return Err(format!("looking for `{shown}` in PATH took too long")),
            _ => return Err(format!("`{shown}` was not found in PATH")),
        };
        self.found.insert(command.program, path.clone());
        command.program = path.into();
        Ok(command)
    }

    /// The user's usual shell, or the system's own if it is not found in
    /// time, so that the window is never left without one.
    pub fn default_shell(&mut self) -> ShellCommand {
        let find = || {
            let mut command = ShellCommand::default_shell();
            let program = command.program.to_str()?;
            command.program = woop_term::find_program(program)?.into();
            Some(command)
        };
        self.default
            .get_or_insert_with(|| {
                bounded::within(LIMIT, find)
                    .flatten()
                    .unwrap_or_else(system_shell)
            })
            .clone()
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
        let mut programs = Programs::default();
        let command = || ShellCommand::new("fish").arg("-l");
        let found = programs.resolve_with(command(), |name| {
            assert_eq!(name, "fish");
            Some(Some(path("fish")))
        });
        let found = found.expect("found");
        assert_eq!(found.program, path("fish").into_os_string());
        assert_eq!(found.args, command().args);
        let never = |_: &str| -> Option<Option<PathBuf>> { panic!("looked for again") };
        let again = programs.resolve_with(command(), never).expect("known");
        assert_eq!(again.program, found.program);
        // A full path needs no looking.
        assert!(programs.resolve_with(found, never).is_ok());
        programs.forget();
        let gone = programs.resolve_with(command(), |_| Some(None));
        assert!(gone.expect_err("gone").contains("not found"));
    }

    #[test]
    fn a_search_that_takes_too_long_is_told_and_not_remembered() {
        let mut programs = Programs::default();
        let slow = programs.resolve_with(ShellCommand::new("sh"), |_| None);
        assert!(slow.expect_err("slow").contains("too long"));
        let later = programs.resolve_with(ShellCommand::new("sh"), |_| Some(Some(path("sh"))));
        assert!(later.is_ok());
    }

    #[test]
    fn there_is_always_a_shell_by_its_full_path() {
        let shell = Programs::default().default_shell();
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
