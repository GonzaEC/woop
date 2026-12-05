//! End-to-end tests that run real processes in a pseudo-terminal.

use std::time::Duration;

use woop_term::{Session, ShellCommand, TerminalSize};

const TIMEOUT: Duration = Duration::from_secs(20);

fn size() -> TerminalSize {
    TerminalSize::new(24, 80)
}

/// A command that prints `text` and exits.
fn print_command(text: &str) -> ShellCommand {
    if cfg!(windows) {
        ShellCommand::new("cmd.exe")
            .arg("/C")
            .arg(format!("echo {text}"))
    } else {
        ShellCommand::new("/bin/sh")
            .arg("-c")
            .arg(format!("echo {text}"))
    }
}

/// An interactive shell with a predictable prompt.
fn interactive_shell() -> ShellCommand {
    if cfg!(windows) {
        ShellCommand::new("cmd.exe").arg("/Q").arg("/K")
    } else {
        ShellCommand::new("/bin/sh").env("PS1", "$ ")
    }
}

#[test]
fn captures_command_output() {
    let mut session = Session::spawn(&print_command("woop-output"), size()).expect("spawn");

    let found = session
        .wait_until(TIMEOUT, |term| term.screen_text().contains("woop-output"))
        .expect("pump");

    assert!(found, "screen was:\n{}", session.terminal().screen_text());
}

#[test]
fn sends_input_to_the_shell() {
    let mut session = Session::spawn(&interactive_shell(), size()).expect("spawn");

    // The input "40+2" never contains the expected result, so finding "42"
    // proves the shell evaluated the command.
    let command: &[u8] = if cfg!(windows) {
        b"set /a 40+2\r"
    } else {
        b"echo $((40+2))\r"
    };
    session.write(command).expect("write");

    let found = session
        .wait_until(TIMEOUT, |term| {
            // The prompt may be printed on the same line as the result
            // when the input is echoed before the shell is ready.
            term.screen_lines()
                .iter()
                .any(|line| line.split_whitespace().last() == Some("42"))
        })
        .expect("pump");

    assert!(found, "screen was:\n{}", session.terminal().screen_text());
}

#[test]
fn resizes_the_terminal() {
    let mut session = Session::spawn(&interactive_shell(), size()).expect("spawn");

    session.resize(TerminalSize::new(10, 40)).expect("resize");

    assert_eq!(session.terminal().size(), TerminalSize::new(10, 40));
    assert_eq!(session.terminal().screen_lines().len(), 10);
}

#[test]
fn notifies_when_output_arrives() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let notify = move || {
        counter.fetch_add(1, Ordering::SeqCst);
    };
    let mut session =
        Session::spawn_with_notifier(&print_command("woop-notify"), size(), notify).expect("spawn");

    let found = session
        .wait_until(TIMEOUT, |term| term.screen_text().contains("woop-notify"))
        .expect("pump");

    assert!(found, "screen was:\n{}", session.terminal().screen_text());
    // The reader queues the output before it notifies: the output can be
    // read in between.
    let deadline = std::time::Instant::now() + TIMEOUT;
    while calls.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(calls.load(Ordering::SeqCst) >= 1);
}

/// A process that never reads its input.
fn idle_process() -> ShellCommand {
    if cfg!(windows) {
        ShellCommand::new("ping.exe")
            .arg("-n")
            .arg("30")
            .arg("127.0.0.1")
    } else {
        ShellCommand::new("sleep").arg("30")
    }
}

#[test]
fn writing_never_blocks_the_caller() {
    use std::sync::mpsc;
    use std::time::Instant;

    // Input that the process never reads fills the pseudo-terminal's
    // buffer; writing must still return at once, so the window never hangs.
    let session = Session::spawn(&idle_process(), size()).expect("spawn");
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let mut session = session;
        let start = Instant::now();
        let mut result = Ok(());
        for _ in 0..32 {
            result = result.and(session.write(&[b'x'; 64 * 1024]));
        }
        let _ = done.send((start.elapsed(), result.is_ok()));
    });

    let (elapsed, _) = finished
        .recv_timeout(Duration::from_secs(10))
        .expect("writing 2 MiB blocked the caller");
    assert!(elapsed < Duration::from_secs(2), "writing took {elapsed:?}");
}

#[test]
fn a_session_started_without_the_integration_takes_no_marks() {
    let mut session = Session::spawn(&idle_process(), size()).expect("spawn");
    session
        .terminal_mut()
        .advance(b"\x1b]133;A\x07$ \x1b]133;B\x07");
    assert!(session.terminal().blocks().is_empty());
}

/// Opens and closes `count` sessions of `command`, from eight threads at
/// once: more than the system has terminals for, should closing not free
/// them, and at the same time, as macOS does not allow by itself.
#[cfg(unix)]
fn open_and_close(command: &ShellCommand, count: usize) {
    std::thread::scope(|scope| {
        for worker in 0..8 {
            scope.spawn(move || {
                for round in 0..count / 8 {
                    let session = Session::spawn(command, size())
                        .unwrap_or_else(|err| panic!("session {round} of {worker}: {err}"));
                    drop(session);
                }
            });
        }
    });
}

/// Closing a session frees its terminal: the system has only so many.
#[cfg(unix)]
#[test]
fn closed_sessions_free_their_terminals() {
    open_and_close(&interactive_shell(), 800);
}

/// Also when the process ignores the signal that asks it to end.
#[cfg(unix)]
#[test]
fn closed_sessions_free_their_terminals_whatever_runs_in_them() {
    let stubborn = ShellCommand::new("/bin/sh")
        .arg("-c")
        .arg("trap '' HUP; exec sleep 60");
    open_and_close(&stubborn, 800);
}
