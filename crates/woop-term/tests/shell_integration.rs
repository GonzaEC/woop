//! End-to-end tests of the shell integration scripts with real shells.

use std::time::Duration;

use woop_term::shell_integration;
use woop_term::{BlockState, Session, ShellCommand, TerminalSize, input};

const TIMEOUT: Duration = Duration::from_secs(30);

/// Runs `command` in `shell` with the integration loaded and returns the
/// finished block's command text and exit code.
fn run_block(session: &mut Session, command: &str) -> (String, Option<i32>) {
    let before = finished(session);
    session
        .write(format!("{command}\r").as_bytes())
        .expect("write");
    let done = session
        .wait_until(TIMEOUT, |term| {
            term.blocks()
                .iter()
                .filter(|block| block.state() == BlockState::Finished)
                .count()
                > before
        })
        .expect("pump");
    assert!(
        done,
        "no block finished for {command:?}; screen was:\n{}",
        session.terminal().screen_text()
    );
    let block = session
        .terminal()
        .blocks()
        .iter()
        .rfind(|block| block.state() == BlockState::Finished)
        .expect("finished block");
    let command = session
        .terminal()
        .block_command(block.id())
        .unwrap_or_default();
    (command, block.exit_code())
}

fn finished(session: &Session) -> usize {
    session
        .terminal()
        .blocks()
        .iter()
        .filter(|block| block.state() == BlockState::Finished)
        .count()
}

/// Starts `command` as Woop does, with the integration loaded and only
/// marks carrying the session's token accepted: blocks then prove that the
/// script signs every mark.
fn start(command: ShellCommand) -> Session {
    let mut session =
        shell_integration::spawn(command, TerminalSize::new(24, 100), || {}).expect("spawn");
    let ready = session
        .wait_until(TIMEOUT, |term| {
            term.blocks()
                .last()
                .is_some_and(|block| block.state() == BlockState::Prompt)
        })
        .expect("pump");
    assert!(
        ready,
        "no prompt was marked; screen was:\n{}",
        session.terminal().screen_text()
    );
    session
}

/// `print_token` prints the `WOOP_TOKEN` environment variable between
/// brackets, as a program started from the shell would see it.
fn check_shell(command: ShellCommand, failing: &str, failing_code: i32, print_token: &str) {
    let mut session = start(command);

    assert_eq!(
        run_block(&mut session, "echo woop"),
        ("echo woop".to_owned(), Some(0))
    );
    assert_eq!(
        run_block(&mut session, failing),
        (failing.to_owned(), Some(failing_code))
    );
    // The script removed the token from the environment, so programs do
    // not inherit it.
    run_block(&mut session, print_token);
    let screen = session.terminal().screen_text();
    assert!(
        screen.lines().any(|line| line.trim_end() == "[]"),
        "the token reached the environment; screen was:\n{screen}"
    );
    reports_its_directory(&mut session);
    submit_from_editor(&mut session);
}

/// After `cd`, the shell reports its new directory with the next prompt,
/// even with characters that need encoding (ADR 0022).
fn reports_its_directory(session: &mut Session) {
    let directory = std::env::temp_dir().join(format!("woop dir;ñ%-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("create directory");
    let expected = directory.canonicalize().expect("canonical directory");
    // Single quotes keep spaces and `;` literal in PowerShell, bash and zsh.
    run_block(session, &format!("cd '{}'", directory.display()));
    let reported = session
        .wait_until(TIMEOUT, |term| {
            term.current_directory()
                .and_then(|reported| std::path::Path::new(reported).canonicalize().ok())
                .is_some_and(|reported| reported == expected)
        })
        .expect("pump");
    assert!(
        reported,
        "reported {:?}, expected {}",
        session.terminal().current_directory(),
        directory.display()
    );
}

/// The shell reports that it waits for a command with an empty line, so
/// Woop's editor can take over, and runs what the editor submits.
fn submit_from_editor(session: &mut Session) {
    wait_for_editor(session);
    let before = finished(session);
    let mode = session.terminal().mode();
    session
        .write(&input::encode_command("echo from-editor", mode))
        .expect("write");
    let done = session
        .wait_until(TIMEOUT, |term| {
            term.blocks()
                .iter()
                .filter(|block| block.state() == BlockState::Finished)
                .count()
                > before
        })
        .expect("pump");
    assert!(
        done,
        "the editor's command did not run; screen was:\n{}",
        session.terminal().screen_text()
    );
    let screen = session.terminal().screen_text();
    assert!(
        screen.lines().any(|line| line.trim_end() == "from-editor"),
        "screen was:\n{screen}"
    );
    wait_for_editor(session);
}

fn wait_for_editor(session: &mut Session) {
    let waiting = session
        .wait_until(TIMEOUT, |term| term.awaiting_command().is_some())
        .expect("pump");
    assert!(
        waiting,
        "the shell never waited for a command with an empty line; screen was:\n{}",
        session.terminal().screen_text()
    );
}

/// Woop's editor panel takes rows from the grid when it appears, so the
/// terminal is resized at the prompt; the shell must still be seen waiting
/// for a command afterwards, and run what the editor submits.
#[cfg(windows)]
#[test]
fn powershell_still_awaits_a_command_after_a_resize_at_the_prompt() {
    let mut session = start(away_from_the_users_files(
        ShellCommand::new("powershell.exe")
            .arg("-NoLogo")
            .arg("-NoProfile"),
        "5",
    ));
    wait_for_editor(&mut session);
    session.resize(TerminalSize::new(22, 100)).expect("resize");
    // Matches on the command's output rather than waiting a fixed time for
    // the shell to react to the resize.
    submit_from_editor(&mut session);
}

#[cfg(windows)]
#[test]
fn a_paste_mode_that_was_printed_does_not_reach_the_next_command() {
    let mut session = start(away_from_the_users_files(
        ShellCommand::new("powershell.exe").arg("-NoProfile"),
        "5",
    ));
    run_block(&mut session, r#"Write-Host "$([char]27)[?2004h""#);
    assert!(session.terminal().mode().bracketed_paste, "left on");
    session.write(b"Read-Host\r").expect("write");
    let running = session
        .wait_until(TIMEOUT, woop_term::Terminal::command_running)
        .expect("pump");
    assert!(running);
    assert!(!session.terminal().mode().bracketed_paste);
}

#[cfg(windows)]
#[test]
fn powershell_runs_the_lines_of_a_command_in_order_if_sent_plain() {
    // What Woop sends at its prompt whatever mode was printed (ADR 0050).
    let mut session = start(away_from_the_users_files(
        ShellCommand::new("powershell.exe").arg("-NoProfile"),
        "5",
    ));
    run_block(&mut session, r#"Write-Host "$([char]27)[?2004h""#);
    let mut mode = session.terminal().mode();
    assert!(mode.bracketed_paste, "left on");
    mode.bracketed_paste = false;
    let before = finished(&session);
    session
        .write(&input::encode_command("$a='first'\n\"$a;second\"", mode))
        .expect("write");
    let done = session
        .wait_until(TIMEOUT, |term| {
            let states = term.blocks().iter().map(woop_term::Block::state);
            states
                .filter(|&state| state == BlockState::Finished)
                .count()
                >= before + 2
        })
        .expect("pump");
    let screen = session.terminal().screen_text();
    assert!(done, "{screen}");
    assert!(
        screen.lines().any(|line| line.trim_end() == "first;second"),
        "{screen}"
    );
}

#[cfg(windows)]
#[test]
fn powershell_marks_blocks() {
    check_shell(
        away_from_the_users_files(
            ShellCommand::new("powershell.exe")
                .arg("-NoLogo")
                .arg("-NoProfile"),
            "5",
        ),
        "cmd /c exit 3",
        3,
        "echo \"[$env:WOOP_TOKEN]\"",
    );
}

#[cfg(unix)]
#[test]
fn bash_marks_blocks() {
    check_shell(
        ShellCommand::new("bash").env("HOME", empty_home("bash")),
        "sh -c 'exit 3'",
        3,
        "echo \"[$WOOP_TOKEN]\"",
    );
}

/// The user's own PROMPT_COMMAND must still see the last exit status.
#[cfg(unix)]
#[test]
fn bash_keeps_the_exit_status_for_the_users_prompt_command() {
    let home = empty_home("bash-status");
    std::fs::write(
        home.join(".bashrc"),
        "PROMPT_COMMAND='echo \"woop-status=$?\"'\n",
    )
    .expect("write .bashrc");
    let mut session = start(ShellCommand::new("bash").env("HOME", &home));

    run_block(&mut session, "sh -c 'exit 3'");

    let screen = session.terminal().screen_text();
    assert!(screen.contains("woop-status=3"), "screen was:\n{screen}");
}

/// Configurations that used to leave bash without the integration.
#[cfg(unix)]
#[test]
fn bash_is_integrated_whatever_its_configuration_says() {
    for (name, config) in [
        ("nounset", "set -u\n"),
        ("semicolon", "PROMPT_COMMAND='true;'\n"),
        ("array", "PROMPT_COMMAND=([2]='true')\n"),
        ("nounset-array", "set -u\nPROMPT_COMMAND=(true true)\n"),
    ] {
        let home = empty_home(&format!("bash-{name}"));
        std::fs::write(home.join(".bashrc"), format!("PS1='$ '\n{config}")).expect("write");
        let mut session = start(ShellCommand::new("bash").env("HOME", &home));
        assert_eq!(
            run_block(&mut session, "echo woop"),
            ("echo woop".to_owned(), Some(0)),
            "{name}"
        );
    }
}

/// A prompt that already carries its own, unsigned marks (as some prompt
/// themes do) must still be wrapped with signed ones: Woop ignores the
/// unsigned marks, so blocks would otherwise never form.
#[cfg(unix)]
#[test]
fn bash_signs_a_prompt_that_has_its_own_marks() {
    let home = empty_home("bash-own-marks");
    std::fs::write(home.join(".bashrc"), "PS1='\\[\\e]133;A\\a\\]$ '\n").expect("write .bashrc");
    let mut session = start(ShellCommand::new("bash").env("HOME", &home));

    assert_eq!(
        run_block(&mut session, "echo woop"),
        ("echo woop".to_owned(), Some(0))
    );
}

/// Changes made to the prompt after Woop wrapped it (a virtual environment
/// prepends its name) survive the next prompt, which reports the directory.
#[cfg(unix)]
fn keeps_changes_to_the_prompt(command: ShellCommand) {
    let mut session = start(command);
    run_block(&mut session, "PS1=\"(venv)$PS1\"");
    run_block(&mut session, "echo after");
    let screen = session.terminal().screen_text();
    assert!(
        screen
            .lines()
            .filter(|line| line.contains("(venv)"))
            .count()
            >= 2,
        "the prompt lost its change; screen was:\n{screen}"
    );
    reports_its_directory(&mut session);
}

#[cfg(unix)]
#[test]
fn bash_keeps_changes_to_the_prompt() {
    let home = empty_home("bash-venv");
    std::fs::write(home.join(".bashrc"), "PS1='$ '\n").expect("write .bashrc");
    keeps_changes_to_the_prompt(ShellCommand::new("bash").env("HOME", &home));
}

/// The user's own files are read: the test's, not those of the machine.
#[cfg(unix)]
#[test]
fn zsh_reads_the_users_files() {
    if !in_path("zsh") {
        return;
    }
    let home = empty_home("zsh-files");
    for name in [".zshenv", ".zshrc"] {
        let text = format!("skip_global_compinit=1; MINE=\"$MINE{name}\"; PS1='$ '\n");
        std::fs::write(home.join(name), text).expect("write");
    }
    let mut session = start(ShellCommand::new("zsh").env("HOME", &home));
    run_block(&mut session, "echo \"mine:$MINE\"");
    let screen = session.terminal().screen_text();
    assert!(
        screen
            .lines()
            .any(|line| line.trim_end() == "mine:.zshenv.zshrc"),
        "{screen}"
    );
}

#[cfg(unix)]
#[test]
fn zsh_keeps_changes_to_the_prompt() {
    if !in_path("zsh") {
        eprintln!("zsh is not installed; skipping");
        return;
    }
    let home = empty_home("zsh-venv");
    std::fs::write(home.join(".zshrc"), "PS1='$ '\n").expect("write .zshrc");
    keeps_changes_to_the_prompt(ShellCommand::new("zsh").env("HOME", &home));
}

#[cfg(unix)]
#[test]
fn zsh_signs_a_prompt_that_has_its_own_marks() {
    if !in_path("zsh") {
        eprintln!("zsh is not installed; skipping");
        return;
    }
    let home = empty_home("zsh-own-marks");
    std::fs::write(home.join(".zshrc"), "PS1=$'%{\\e]133;A\\a%}$ '\n").expect("write .zshrc");
    let mut session = start(ShellCommand::new("zsh").env("HOME", &home));

    assert_eq!(
        run_block(&mut session, "echo woop"),
        ("echo woop".to_owned(), Some(0))
    );
}

#[cfg(unix)]
#[test]
fn zsh_marks_blocks() {
    if !in_path("zsh") {
        eprintln!("zsh is not installed; skipping");
        return;
    }
    check_shell(
        ShellCommand::new("zsh").env("HOME", empty_home("zsh")),
        "sh -c 'exit 3'",
        3,
        "echo \"[$WOOP_TOKEN]\"",
    );
}

/// A configuration that exports the prompt gives no program the token.
#[cfg(unix)]
fn an_exported_prompt_has_no_token(command: ShellCommand) {
    let mut session = start(command);
    run_block(&mut session, "set -a");
    let (_, code) = run_block(
        &mut session,
        "export PS1; printenv | grep -c 'woop=[0-9a-f]' | sed 's/^/found /'",
    );
    assert_eq!(code, Some(0));
    let screen = session.terminal().screen_text();
    assert!(
        screen.lines().any(|line| line.trim_end() == "found 0"),
        "{screen}"
    );
}

#[cfg(unix)]
#[test]
fn bash_exports_no_token_with_the_prompt() {
    if in_path("bash") {
        an_exported_prompt_has_no_token(
            ShellCommand::new("bash").env("HOME", empty_home("bash-export")),
        );
    }
}

#[cfg(unix)]
#[test]
fn zsh_exports_no_token_with_the_prompt() {
    if in_path("zsh") {
        an_exported_prompt_has_no_token(
            ShellCommand::new("zsh").env("HOME", empty_home("zsh-export")),
        );
    }
}

/// bash 3.2 (macOS) says that it never asks for bracketed paste; later ones
/// do not.
#[test]
#[cfg(unix)]
fn bash_says_whether_it_takes_pastes() {
    if !in_path("bash") {
        return;
    }
    let mut session = start(ShellCommand::new("bash").env("HOME", empty_home("bash-paste")));
    run_block(
        &mut session,
        "echo \"v$((BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1]))\"",
    );
    let screen = session.terminal().screen_text();
    let version = screen
        .lines()
        .find_map(|line| line.trim_end().strip_prefix('v')?.parse::<u32>().ok())
        .expect("version");
    assert_eq!(session.terminal().prompt_takes_pastes(), version >= 404);
}

/// PowerShell with a place of its own for its history: what a test types
/// must not be in the user's.
fn away_from_the_users_files(command: ShellCommand, name: &str) -> ShellCommand {
    use std::sync::atomic::{AtomicU32, Ordering};
    // One for each session: they run at the same time.
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = format!("woop-pwsh-{name}-{}-{unique}", std::process::id());
    let dir = std::env::temp_dir().join(dir);
    std::fs::create_dir_all(&dir).expect("create");
    command
        // Where Windows keeps the rest of the profile from.
        .env("USERPROFILE", &dir)
        .env("HOME", &dir)
        .env("XDG_DATA_HOME", &dir)
        .env("XDG_CONFIG_HOME", &dir)
        // Its line editor makes lock files there, under a folder that each
        // PowerShell started at the same time may create: on macOS, one
        // of them could fail to (ENOENT) and stop the line editor.
        .env("TMPDIR", &dir)
}

/// What the tests type is not added to the user's own history.
#[cfg(windows)]
#[test]
fn powershell_of_the_tests_keeps_its_history_away_from_the_users() {
    let command = ShellCommand::new("powershell.exe").arg("-NoProfile");
    let mut session = start(away_from_the_users_files(command, "5"));
    run_block(
        &mut session,
        "(Get-PSReadLineOption).HistorySavePath.Contains('woop-pwsh-')",
    );
    let screen = session.terminal().screen_text();
    assert!(
        screen.lines().any(|line| line.trim_end() == "True"),
        "{screen}"
    );
}

/// PowerShell 7, where it is installed: every runner of CI has it.
fn pwsh() -> Option<ShellCommand> {
    let name = if cfg!(windows) { "pwsh.exe" } else { "pwsh" };
    if !in_path(name) {
        eprintln!("pwsh is not installed; skipping");
        return None;
    }
    let command = ShellCommand::new(name).arg("-NoLogo");
    // Its first start would look for news of it.
    let command = command.env("POWERSHELL_UPDATECHECK", "Off");
    Some(away_from_the_users_files(command, "7"))
}

#[test]
fn powershell_7_marks_blocks() {
    let Some(command) = pwsh() else {
        return;
    };
    let failing = if cfg!(windows) {
        "cmd /c exit 3"
    } else {
        "sh -c 'exit 3'"
    };
    check_shell(
        command.arg("-NoProfile"),
        failing,
        3,
        "echo \"[$env:WOOP_TOKEN]\"",
    );
}

/// A profile that defines its own prompt, as themes do, is wrapped.
#[cfg(unix)]
#[test]
fn powershell_7_wraps_the_prompt_of_the_profile() {
    let Some(command) = pwsh() else {
        return;
    };
    let home = empty_home("pwsh-profile");
    let profile = home.join(".config").join("powershell");
    std::fs::create_dir_all(&profile).expect("create");
    std::fs::write(
        profile.join("Microsoft.PowerShell_profile.ps1"),
        "function prompt { \"own:$LASTEXITCODE> \" }\n",
    )
    .expect("write the profile");
    let command = command
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"));
    let mut session = start(command);
    assert_eq!(
        run_block(&mut session, "sh -c 'exit 3'"),
        ("sh -c 'exit 3'".to_owned(), Some(3))
    );
    // It still sees how the last command ended.
    let shown = session
        .wait_until(TIMEOUT, |term| term.screen_text().contains("own:3>"))
        .expect("pump");
    assert!(shown, "{}", session.terminal().screen_text());
    submit_from_editor(&mut session);
}

#[cfg(unix)]
fn fish(name: &str, config: &str) -> Option<ShellCommand> {
    if !in_path("fish") {
        eprintln!("fish is not installed; skipping");
        return None;
    }
    let home = empty_home(name);
    let directory = home.join(".config").join("fish");
    std::fs::create_dir_all(&directory).expect("create");
    std::fs::write(directory.join("config.fish"), config).expect("write the configuration");
    let command = ShellCommand::new("fish")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local"));
    Some(command)
}

#[cfg(unix)]
#[test]
fn fish_marks_blocks() {
    let Some(command) = fish("fish", "set -g fish_greeting\n") else {
        return;
    };
    check_shell(command, "sh -c 'exit 3'", 3, "echo \"[$WOOP_TOKEN]\"");
}

/// A prompt of the user's own is wrapped, and sees how the last command
/// ended.
#[cfg(unix)]
#[test]
fn fish_wraps_the_prompt_of_the_configuration() {
    let config = "set -g fish_greeting\nfunction fish_prompt; echo -n \"own:$status> \"; end\n";
    let Some(command) = fish("fish-prompt", config) else {
        return;
    };
    let mut session = start(command);
    run_block(&mut session, "sh -c 'exit 3'");
    let shown = session
        .wait_until(TIMEOUT, |term| term.screen_text().contains("own:3>"))
        .expect("pump");
    assert!(shown, "{}", session.terminal().screen_text());
}

/// A fresh home directory, so the user's own configuration does not affect
/// the test.
#[cfg(unix)]
fn empty_home(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("woop-integration-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create home");
    // Ubuntu's own configuration of zsh asks a question before anything
    // else if a directory of the system is open to others, as on the runner.
    std::fs::write(
        dir.join(".zshenv"),
        "skip_global_compinit=1
",
    )
    .expect("write .zshenv");
    dir
}

/// Whether `program` is installed. On CI one that should be there fails the
/// test instead of skipping it: a test that was skipped looks like one that
/// passed.
fn in_path(program: &str) -> bool {
    let there = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()));
    // The one that nothing installs (ADR 0055).
    let absent = program == "fish" && cfg!(target_os = "macos");
    let required = std::env::var_os("CI").is_some() && !absent;
    assert!(
        there || !required,
        "{program} is not installed on this runner"
    );
    there
}
