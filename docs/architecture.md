# Architecture

Woop is a Cargo workspace split into small crates with clear responsibilities. The terminal engine has no dependency on the user interface, so it can be tested in isolation.

```mermaid
graph TD
    app["woop-app<br/>window, GPU rendering, input, UI"]
    term["woop-term<br/>VT parsing, grid, command blocks"]
    pty["woop-pty<br/>shell process + pseudo-terminal"]
    config["woop-config<br/>configuration, themes, keybindings"]
    ai["woop-ai<br/>empty for now"]

    app --> term
    app --> config
    term --> pty
```

## Data flow

1. **`woop-pty`** spawns the user's shell attached to a pseudo-terminal (ConPTY on Windows, the native PTY interface on Unix) and exposes byte streams for reading output and writing input.
2. **`woop-term`** parses the output stream (VT/ANSI escape sequences) and updates the screen grid and scrollback. Shell integration markers split the stream into **command blocks**: prompt, command, output and exit status.
3. **`woop-app`** renders the grid and blocks on the GPU, translates keyboard and mouse events into input for the shell, and hosts the interface: the sessions sidebar, tabs, splits, the command palette, the settings, search, and the editor-like input. It starts command-line agents in sessions of their own and follows what they do from their output ([ADR 0031](adr/0031-agent-sessions.md), [ADR 0033](adr/0033-agent-state-from-output.md)).
4. **`woop-config`** reads and validates the user's `config.toml` (font, shell, agents, colours and themes) into its own types, reports when the file changes ([ADR 0020](adr/0020-toml-configuration.md)), and writes the changes made in the settings while keeping the rest as it is ([ADR 0036](adr/0036-settings-write-the-configuration.md)). Its `[keys]` table changes the keyboard shortcuts ([ADR 0021](adr/0021-configurable-keybindings.md)). It also keeps what is remembered between runs ([ADR 0039](adr/0039-remember-sessions.md)).
5. **`woop-ai`** is empty, and nothing depends on it: Woop works with the command-line agents people already use.

## Core types

| Type | Crate | Role |
| --- | --- | --- |
| `Pty` | `woop-pty` | Owns the pseudo-terminal and the child process: input, resize, exit status |
| `Terminal` | `woop-term` | Pure emulation state: feed it bytes, read the screen. No I/O, fully unit-testable |
| `Session` | `woop-term` | Connects a `Pty` to a `Terminal`, reads output on a background thread and answers terminal queries |
| `Block` | `woop-term` | One command from the shell integration: stable id, exit code, duration, collapsed state and position in the scrollback. Its command text is read on request, as displayed (`Terminal::block_command`) |
| `ScreenBlock` | `woop-term` | A block as it appears in a `Screen`: rows in view, state, exit code, duration |
| `Screen` | `woop-term` | Snapshot of the visible cells, colours and cursor in Woop's own types, ready to draw |
| `input` | `woop-term` | Encodes key presses and pasted text into the bytes applications expect |
| `TerminalView` | `woop-app` | iced canvas program that draws a `Screen` and turns window events into messages |
| `Tabs` | `woop-app` | The sessions, how their panes are laid out and which has the focus, by number: nothing in it starts a session, so all of it is tested without one |
| `Pane` | `woop-app` | One terminal of the window: a session, its grid, its command editor; tabs lay panes out with iced's pane grid ([ADR 0019](adr/0019-tabs-and-split-panes.md)) |

## Threading model

PTY reading runs on a dedicated thread per session, so slow rendering never blocks the shell and a busy shell never blocks the UI. The reader thread forwards raw output over a bounded queue (at most 256 KiB; when it is full the process blocks on its writes) and notifies the application, at most once until the next `Session::pump` ([ADR 0010](adr/0010-screen-snapshots-and-wakeups.md)). The application then pumps, which applies output up to a limit of bytes and time and asks to be woken again if more is waiting ([ADR 0041](adr/0041-bound-output-by-bytes-and-time.md)), takes a `Screen` snapshot and redraws ([ADR 0013](adr/0013-bound-the-cost-of-program-output.md)). Input goes the other way through a second thread per session: keys, paste and replies to terminal queries are queued (at most 16 MiB) and written by the writer thread, so a process that stops reading its input never blocks the UI ([ADR 0015](adr/0015-write-input-on-a-dedicated-thread.md)). When the shell is idle, Woop does no work.

## Shell integration

Command blocks rely on the shell emitting OSC 133 semantic prompt marks around the prompt, the command and its output. Woop ships integration scripts for PowerShell, bash, zsh and fish in `crates/woop-term/shell/` and loads them automatically after the user's own configuration (`woop_term::shell_integration`). `woop-term` reads the marks from the output stream and keeps a list of `Block`s, whose positions are anchored to logical lines so they survive resizing ([ADR 0011](adr/0011-shell-integration-and-command-blocks.md)). Shells without integration work as in any terminal, without blocks. Each session's marks carry a random token that Woop passes to the scripts in the environment, and `Terminal::require_mark_token` makes the scanner ignore marks without it, so output cannot forge blocks or turn the command editor on and off ([ADR 0018](adr/0018-per-session-mark-token.md)). The prompt-start mark also carries the shell's current directory (`Terminal::current_directory`), where new tabs and panes start ([ADR 0022](adr/0022-working-directory-from-signed-marks.md)).

`Terminal::screen` builds each snapshot from a list of view rows. With no collapsed block this is simply the grid lines in view; with collapsed blocks, each hidden output becomes one summary row, and the view is filled from above at the bottom of the scrollback or from its top line when scrolled back. Scrolling, jumping between blocks and mapping mouse positions to text all go through the same rows, so they agree with what is drawn. The rows hidden by folds are found in one walk over the grid per snapshot.

## Command palette

The command palette (`palette.rs`) lists Woop's actions and runs the one chosen. While it is open the window reads the keyboard itself, through iced's keyboard subscription, rather than through a text field: the panes stop taking keys and any keyboard input already read by a pane is dropped, so nothing typed into the palette reaches a shell. Commands that act on a pane run only on the pane focused when the palette opened. The search does not use input methods.

## Command editor

When the shell waits for a command with an empty line (`Screen::awaiting_command`, from the marks and the cursor position), Woop's own editor, an iced text editor in a panel under the grid, turns on and takes the keys for the rest of that prompt (`Screen::command_prompt`), even if output moves the cursor ([ADR 0016](adr/0016-command-editor-at-the-prompt.md)). `gate::Gate` tracks which prompt it belongs to. The widget only passes key presses on; the application decides what each one means when it handles it (`keys::editor_key`), with its state at that moment ([ADR 0017](adr/0017-command-editor-key-handling.md)). Enter sends the text through `input::encode_command` (sanitised like a paste, then a carriage return), asking for a second Enter if the shell's line may no longer be empty; Tab completes paths and commands from the history in a list over the grid (`completion`), listing directories on a thread of their own, and hands the text to the shell's own completion when Woop has nothing to offer; Ctrl+R hands it to the shell's history search ([ADR 0023](adr/0023-history-and-path-completions.md)). For a command with a specification (`woop_config::spec`, bundled TOML files plus the user's own), `specs::suggest` walks the words before the cursor to offer subcommands, options and values, and `lookup` reads git refs and SSH hosts from files, never by running a program ([ADR 0024](adr/0024-command-specifications.md)). Submitted commands are kept in an in-memory `History`, followed by the commands `shell_history` reads from the shell's own history file, which Woop never writes. Without shell integration, in full-screen applications and while a command runs, keys reach the shell as before.

## Key dependencies

| Area | Choice | Reason |
| --- | --- | --- |
| UI and rendering | [iced](https://iced.rs) | GPU-accelerated through wgpu, cross-platform, Elm-style architecture |
| Terminal emulation | [alacritty_terminal](https://crates.io/crates/alacritty_terminal) | Mature, well-tested VT parser, screen grid and scrollback |
| Pseudo-terminal | [portable-pty](https://crates.io/crates/portable-pty) | Unified API over ConPTY and Unix PTYs |
| Configuration | [serde](https://serde.rs) + [toml](https://crates.io/crates/toml) | Human-readable configuration |
