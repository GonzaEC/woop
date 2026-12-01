# Roadmap

Each milestone produces something that can be built, run and tested, and is closed with a security and performance audit of what it added (see "Reviews" in `AGENTS.md`). Woop aims to be a complete terminal for daily work with agents: after the engine (milestones 0 to 6) and a first design pass (milestone 7), the interface grows around sessions, agents and settings. Each milestone that changes the interface starts from drawn designs the user chooses from.

## Quality track

What is done. What is open is under "Left before the first release".

Security, tests and performance come before new features ([ADR 0012](adr/0012-security-tests-performance-priorities.md)). This work runs alongside the milestones and takes precedence over them.

- [x] **Security baseline.** `unsafe` forbidden across the workspace; dependency audit in CI (known vulnerabilities, licences, sources); automated dependency updates; read-only CI permissions.
- [x] **Security hardening.** Programs cannot use the clipboard (OSC 52); bounded queue and bounded work per pump between the output reader and the window; shell integration files private to their owner; block tracking that stays cheap under a flood of marks ([ADR 0013](adr/0013-bound-the-cost-of-program-output.md)).
- [x] **Robustness tests.** Property-based tests showing that the emulator, the mark scanner and the input encoders never panic or hang on arbitrary input ([ADR 0014](adr/0014-property-based-robustness-tests.md)).
- [x] **Replies off the interface thread.** Input, paste and replies to terminal queries are written by a dedicated thread with a bounded backlog, and replies are limited per pump, so a process that does not read its input cannot stall the window ([ADR 0015](adr/0015-write-input-on-a-dedicated-thread.md)).
- [x] **Signed shell integration marks.** Marks count only if they carry a per-session token that Woop passes to its integration scripts, so displayed files, remote hosts and background jobs cannot forge blocks or exit codes, or turn the command editor on or off ([ADR 0018](adr/0018-per-session-mark-token.md)).
- [ ] **Benchmarks.** Measured throughput of parsing and snapshotting, startup time and memory use in release builds, tracked over time.

## Left before the first release

Every feature planned for the first release is done (milestones 0 to 11). What is left is below: each item was compared with the code on 2026-12-01 (figures were not measured again), and none is known to be of high or medium severity. Items marked *decide* may end as a known limit instead of a change.

### 1. Security and files

- [ ] Unix: the configuration file, the shell's history, the files read for completion and the integration scripts belong to the user, as do the directories above them, with no writable ancestor without the sticky bit; they are opened without following links and without blocking, and a failure to check is a refusal.
- [ ] Windows: check the owner or the access rights of the configuration file instead of assuming `%APPDATA%` is private. A replaced `config.toml` keeps its permissions, and a dangling link is followed.
- [ ] bash and zsh keep the token in `PS1`, which a configuration may export to programs: print the marks from the prompt hooks instead. The bits of the token come from the operating system.
- [ ] `Session::spawn` accepts unsigned marks (the application never uses it for shells): require an explicit choice.
- [ ] The emulator stores every combining mark of a cell, with no limit: bound it, with a filter that reads output exactly as its parser does.
- [ ] Repeating a character (`CSI b`) costs up to 65,535 cells for a few bytes: bound it like the rest of the output.
- [ ] bash 3.2 never asks for bracketed paste, but is believed at its prompt.
- [ ] The time no key reaches a pane after a session ends runs from when that is handled, not from when the next one is drawn.
- [ ] Windows: a shell started inside a directory could load libraries planted there. Not demonstrated (*decide*).
- [ ] A mapped network drive counts as local when sessions are restored.
- [ ] The searches for agents and for remembered directories leave a thread stuck for each question to a drive that does not answer.

### 2. Daily use

- [ ] The editor keeps its keys when output switches to the alternate screen while there is text in it.
- [ ] The editor's panel counts the lines that are shown, so a long wrapped line does not scroll inside one row nor walk the history. Alt with a letter types nothing.
- [ ] Tab in the completion list accepts while Shift+Tab moves up: choose one convention (*decide*).
- [ ] Completion and colours understand `NAME=value`, wrappers (`sudo`, `env`), `+toolchain`, `--option=value`, options that are not known, and the first line of a command of several lines. Wide characters in the list are measured as the grid does.
- [ ] Search finds a match that wraps onto the next row. Search, renaming and menus take an input method.
- [ ] Selecting a fold's summary selects what it stands for.
- [ ] The grid: no row of shift when a command hides the cursor, history instead of blank rows at the top of the scrollback, and a command that is not dimmed where output rewrote its row.
- [ ] A block's actions act only where they are drawn, leave room in narrow panes, and copying a command has a gesture that does not clash with moving windows on Linux besides them.
- [ ] A notice that appears or goes does not rebuild the panes' widgets. If a session being renamed ends, something says so.
- [ ] Settings: fields follow a change made by hand, the font size says when it is at its limit, Ctrl+, types no comma, and the arguments of the shell are written back as they were.
- [ ] Shortcuts that the fixed keys take first, and Option with a character on macOS, are reported instead of ignored.
- [ ] bash 5.1 and later: the elements of an array `PROMPT_COMMAND` after the first run before Woop's prompt hook.

### 3. Performance and memory

- [ ] Benchmarks (above), run by `scripts/audit.sh`.
- [ ] One budget for the history of every pane: each keeps up to 10,000 lines, about 60 MB at 200 columns when full.
- [ ] One budget per frame for panes that flood at once, the focused one first.
- [ ] `Terminal::screen` at 100x300 takes eight times what it takes at 50x200: find out why. The used rows are found in the same walk, and the folds are kept between snapshots.
- [ ] The caret of the editor redraws twice per second at an idle prompt: measure it, or draw one that does not.
- [ ] Sessions are restored one at a time, the shown one first; what is remembered is written off the interface thread.
- [ ] A frame with 32 sessions costs 0.9 to 2.4 ms more than before the studio interface.
- [ ] Marks are formatted by the emulator for a message it never prints, which caps output heavy in them at about 30 MB/s.
- [ ] History matching at its worst takes 360 µs; the files of specifications have no total limit.

### 4. Tests and upkeep

- [ ] End-to-end tests for fish, and for PowerShell 7 with a profile that defines its own prompt.
- [ ] The window's bookkeeping of tabs, focus, close requests and overlays moves into a type of its own, tested without starting sessions.
- [ ] Every text of the window that programs choose is shaped within the budget (ADR 0034).
- [ ] Dead code: a space as a character in `bindings.rs`.

### 5. Release

- [ ] A security review of the fixes of [ADR 0050](adr/0050-believe-the-paste-mode-only-from-who-set-it.md), and of everything above.
- [ ] The audit (`scripts/audit.sh`), with long runs in debug and release, and what [deferred checks](deferred-checks.md) lists.
- [ ] The manual tests of [deferred checks](deferred-checks.md) on Windows; macOS and Linux tried by a person at least once.
- [ ] Contrast of secondary text in each theme.
- [ ] Packages for each platform built and published from CI, with checksums; signed installers (*decide*: signing costs money).

### Known limits

Accepted as they are, with the reason:

- `,`, `;` and `=` split the arguments of batch files: it is how `cmd.exe` reads them, and they run nothing else.
- Output of the command that runs can turn bracketed paste on for itself: Woop cannot tell who asked (ADR 0050).
- Cargo configuration in folders above the repository applies to the installer: who can write there can change the repository.
- If the thread of a timer cannot start, symbols and an agent's badge wait for the next redraw: the system is out of threads.
- A symbol whose trial the system interrupted is remembered as slow until the font changes, and a pane that always prints unknown symbols can delay those of others: the budget keeps the window responsive.
- The nesting check before parsing a specification can be fooled; the TOML parser's own limit still refuses such files (tested).
- The thread that watches the configuration lives as long as the program.

## Milestones

- [x] **0. Foundation.** Cargo workspace, CI on Windows, macOS and Linux, contribution guidelines.
- [x] **1. Headless core.** Spawn a shell through a PTY and parse its output into a screen grid, with tests.
- [x] **2. Classic terminal.**
  - [x] Window, GPU rendering of the grid, colours and text attributes, cursor.
  - [x] Keyboard input, paste, scrollback, resize.
  - [x] Mouse selection (drag, double click for words, triple click for lines, Alt+drag for blocks) and copy.
- [x] **3. Command blocks.**
  - [x] Shell integration for PowerShell, bash, zsh and fish; commands tracked as blocks with exit status and duration.
  - [x] Blocks in the interface: a coloured bar per block (running, succeeded, failed), separators, exit code and duration, jump between blocks (Ctrl+Shift+Up/Down, Cmd+Up/Down on macOS), click the bar to select a block's output.
  - [x] Collapse a block's output (double-click its bar) and copy a block's command (Alt+click its bar).
  - [x] Right click pastes the clipboard.
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: copied commands now match what is displayed and cost bounded work per mark; blocks are identified by stable ids; folds near the top of the scrollback, scrolling and jumping with folds; per-frame cost with many collapsed blocks; bash keeps the exit status for the user's `PROMPT_COMMAND` and leaves a user's DEBUG trap alone. Low findings are listed under "Left before the first release".
- [x] **4. Editor-like input.**
  - [x] Command editor at the prompt: multi-line text with a free cursor, mouse and keyboard selection, copy, cut and paste; Enter runs, Shift+Enter breaks the line; in-memory history on Up and Down; Tab and Ctrl+R hand off to the shell's own completion and history search ([ADR 0016](adr/0016-command-editor-at-the-prompt.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: keys are decided when handled, so keys typed just after Enter reach the shell as typed and focus is never lost; only keys that keep the shell's line empty reach it from the editor; AltGr characters are typed instead of running shortcuts; the editor's text is bounded (a long single line made every key slow); the panel shrinks only at a new prompt; clearer panel states ([ADR 0017](adr/0017-command-editor-key-handling.md)). Low findings are listed under "Left before the first release".
- [x] **5. Workspace.**
  - [x] Tabs and split panes: each pane runs its own shell with its own command editor; new tab, close pane (asking again when a command is running), next and previous tab, split right or down, move the focus, drag the splits ([ADR 0019](adr/0019-tabs-and-split-panes.md)).
  - [x] Command palette (Ctrl+Shift+P, Cmd+Shift+P on macOS): search and run tab, pane, block, clipboard and configuration commands; while it is open no key reaches a shell.
  - [x] TOML configuration with live reload: font, shell, colours and two built-in themes ([ADR 0020](adr/0020-toml-configuration.md), [configuration](configuration.md)).
  - [x] Configurable shortcuts: the `[keys]` table gives any palette action a shortcut or removes it, with the platform's copy and paste keys fixed ([ADR 0021](adr/0021-configurable-keybindings.md)).
  - [x] New tabs and panes start in the focused pane's directory, which the shell reports in its signed prompt marks ([ADR 0022](adr/0022-working-directory-from-signed-marks.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: the shell integration, and its token, load only with shell arguments known not to keep the scripts from running (a login bash, for example, left the token exported to every program); bash reads the integration before its own options; on Unix a configuration directory others can write is refused before the file is opened, so a planted pipe cannot block the window; "Close pane" from the palette can be confirmed, and the notice names the shortcut in effect; palette commands for a pane do nothing once that pane has closed; a configured shell that cannot start falls back to the default shell with a notice, instead of closing the window; a prompt without a usable directory forgets the previous one; bash and zsh encode the directory only when it changes, without a subshell (a prompt took 13 ms in Git Bash, now under 1 ms); panes in hidden tabs no longer take a snapshot of their screen on every output. Low findings are listed under "Left before the first release".
- [x] **6. Completions.**
  - [x] History and path completions: Tab in the command editor completes paths from the shell's directory and commands from the history (Woop's own and the shell's history file, read only), in a list over the grid; with nothing to offer it hands off to the shell as before ([ADR 0023](adr/0023-history-and-path-completions.md)).
  - [x] Command specifications: subcommands, options and argument values for `git`, `cargo`, `rustup`, `npm`, `docker`, `kubectl`, `ssh`, `scp`, `gh` and `pip`, and the user's own in TOML; git refs and SSH hosts read from files, never by running a program ([ADR 0024](adr/0024-command-specifications.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: on Windows, completion no longer follows symbolic links (in listings and repositories) that could point at a network share and offer the user's credentials, and git names must be valid ref names; one stricter definition of characters that display misleadingly, also applied to history commands (which keep their tabs); bash on Windows completes paths and git values (its `/c/...` directory is converted); a single completion of the word is inserted even when history also matches, and a quoted shared beginning is not inserted; a late list lets Enter run the command, a late empty result no longer hands the line to the shell, and any edit closes the list; specifications can give later arguments their own kind (`rest`), and arguments after `--` complete as paths; docker's top-level options are no longer offered after its subcommands; the bundled specifications are parsed once and not on the interface thread, and path matching no longer allocates per entry; property tests for command lines, quoting, history files, repository and SSH files and specification files, and a test that runs the real shells on quoted names ([ADR 0025](adr/0025-completion-refinements-from-the-milestone-6-audit.md)). Low findings are listed under "Left before the first release".
- [x] **7. Interface design.** One design pass over the whole interface once its features are in place: how the command editor relates to the prompt and the blocks (today it sits far from the prompt on a mostly empty screen, its marker is small and faint, and the panel does not read as part of the current block), blocks, tabs, panels and the default theme.
  - [x] The output sits just above the command editor while the screen is not full, and the editor's panel reads as part of the current block: the waiting prompt's bar runs into the panel, on a raised background, with a clearer marker ([ADR 0026](adr/0026-output-above-the-command-editor.md)).
  - [x] One visual language for the rest of the window: tabs on a raised strip with a `+`, block results as tinted chips (✓, ✗ with the exit code, ● running), the completion list as a card with aligned columns and a key hint, the command palette as a centred card over the dimmed window with shortcuts as keycaps, and notices as slim banners in the warning colour ([ADR 0027](adr/0027-one-visual-language-for-the-window.md)).
  - [x] Default theme: deep ink with a teal accent and crisper colours, chosen from three palettes drawn on the new interface; the light theme takes the same accent ([ADR 0028](adr/0028-default-theme-deep-ink-with-a-teal-accent.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: selecting the blank rows below the output no longer moves it, and drags stop at the last row shown; inverse and decorated blanks count as used; the output makes room for an open completion card, so the prompt stays in view; clicks above the output no longer act on the first block; the pane draws again when its focus changes; notices stay on one line; long completion labels end in an ellipsis and are no longer copied on every view; the palette's hover is lighter than its choice; darker success, failure and accent colours and firmer faint text in the light theme ([ADR 0029](adr/0029-interface-refinements-from-the-milestone-7-audit.md)). Low findings are listed under "Left before the first release".
- [x] **8. Sessions sidebar and agent sessions.**
  - [x] Sidebar: a vertical sidebar of sessions replaces the tab strip. Each session shows its name (renamable), an icon by kind, its directory and its status. Sessions are grouped by project, can be reordered from their menu, and the sidebar can be hidden and resized ([ADR 0030](adr/0030-sessions-sidebar.md), [ADR 0035](adr/0035-studio-interface.md)).
  - [x] Agent sessions: presets for command-line agents (in the configuration, with defaults for common ones found in `PATH`) open in sessions of their own ([ADR 0031](adr/0031-agent-sessions.md)).
  - [x] Agent status: Woop follows their state from the output (activity, the bell, and desktop-notification sequences, whose text is untrusted, cleaned and bounded), marks sessions that need attention, can jump to the next one, and marks the taskbar while the window is in the background ([ADR 0033](adr/0033-agent-state-from-output.md)).
  - [x] Sessions are remembered ([ADR 0039](adr/0039-remember-sessions.md)).
  - [x] Milestone audit, together with milestones 9 to 11. Low findings are listed under "Left before the first release".
  - [x] Desktop notifications on Windows while the window is in the background, off by default ([ADR 0043](adr/0043-desktop-notifications.md)).
- [x] **9. Settings.**
  - [x] A settings view inside the window: themes with previews, fonts, shell, agent presets and a shortcut editor that records keys. It writes the configuration file while keeping the user's comments and layout, atomically and privately ([ADR 0036](adr/0036-settings-write-the-configuration.md)).
  - [x] The completion specifications, where each comes from, and what is wrong with the user's files.
- [x] **10. Rich blocks.**
  - [x] Actions on hover (copy command, copy output, edit and run again, collapse), the command kept in view, search in the output with highlighted matches, and going to the previous and next failed command ([ADR 0037](adr/0037-search-and-sticky-commands.md), [ADR 0040](adr/0040-prompts-stand-back.md)).
  - [x] The directory, status and duration next to the command that stays in view, and a list of the commands with a filter for those that failed ([ADR 0042](adr/0042-list-of-commands.md)).
- [x] **11. Advanced input editor.** The command is coloured as it is read (command, subcommand, option, path, string), with ghost suggestions from the history and specifications while typing ([ADR 0038](adr/0038-colours-and-suggestions-in-the-editor.md)).
- **12. AI providers and assistant.** Set aside: Woop works with the command-line agents people already use and brings no model of its own for now. The `woop-ai` crate stays empty.
- [ ] **13. Distribution.** Signed installers and packages for each platform, published from CI.
  - [x] Windows: a script builds and installs Woop for the user, with its icon, shortcut and uninstaller.
