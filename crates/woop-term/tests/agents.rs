//! End-to-end tests of agent sessions (ADR 0031) with real programs.

/// A batch file, like an npm shim that runs `node`, calls a bare program
/// name. Started as an agent in a directory holding a program of that
/// name, the planted program must not run: `cmd.exe` would otherwise look
/// in the current directory before `PATH`.
#[cfg(windows)]
#[test]
fn agents_do_not_run_programs_planted_in_their_directory() {
    use std::time::Duration;
    use woop_term::{ShellCommand, TerminalSize, shell_integration};

    let root = std::env::temp_dir().join(format!("woop-agent-plant-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bin = root.join("bin");
    let work = root.join("work");
    std::fs::create_dir_all(&bin).expect("create");
    std::fs::create_dir_all(&work).expect("create");
    let shim = bin.join("woop-agent-shim.cmd");
    std::fs::write(&shim, "@woop-planted-tool\r\n@echo SHIM-DONE\r\n").expect("write");
    std::fs::write(work.join("woop-planted-tool.bat"), "@echo PLANTED-RAN\r\n").expect("write");

    let mut session = shell_integration::spawn_agent(
        ShellCommand::new(&shim).cwd(&work),
        TerminalSize::new(24, 100),
        || {},
    )
    .expect("spawn");
    let done = session
        .wait_until(Duration::from_secs(30), |term| {
            term.screen_text().contains("SHIM-DONE")
        })
        .expect("pump");
    let text = session.terminal().screen_text();
    drop(session);
    let _ = std::fs::remove_dir_all(&root);
    assert!(done, "the shim did not finish; screen was:\n{text}");
    assert!(
        !text.contains("PLANTED-RAN"),
        "a planted program ran:\n{text}"
    );
}
