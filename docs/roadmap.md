# Roadmap

Each milestone produces something that can be built, run and tested, and is closed with a security and performance audit of what it added (see "Reviews" in `AGENTS.md`). Features come first; the look of the interface is designed in one pass once they are in place (milestone 7).

## Quality track

Security, tests and performance come before new features ([ADR 0012](adr/0012-security-tests-performance-priorities.md)). This work runs alongside the milestones and takes precedence over them.

- [x] **Security baseline.** `unsafe` forbidden across the workspace; dependency audit in CI (known vulnerabilities, licences, sources); automated dependency updates; read-only CI permissions.
- [x] **Security hardening.** Programs cannot use the clipboard (OSC 52); bounded queue and bounded work per pump between the output reader and the window; shell integration files private to their owner; block tracking that stays cheap under a flood of marks ([ADR 0013](adr/0013-bound-the-cost-of-program-output.md)).
- [x] **Robustness tests.** Property-based tests showing that the emulator, the mark scanner and the input encoders never panic or hang on arbitrary input ([ADR 0014](adr/0014-property-based-robustness-tests.md)).
- [x] **Replies off the interface thread.** Input, paste and replies to terminal queries are written by a dedicated thread with a bounded backlog, and replies are limited per pump, so a process that does not read its input cannot stall the window ([ADR 0015](adr/0015-write-input-on-a-dedicated-thread.md)).
- [x] **Signed shell integration marks.** Marks count only if they carry a per-session token that Woop passes to its integration scripts, so displayed files, remote hosts and background jobs cannot forge blocks or exit codes, or turn the command editor on or off ([ADR 0018](adr/0018-per-session-mark-token.md)).
- [ ] **Benchmarks.** Measured throughput of parsing and snapshotting, startup time and memory use in release builds, tracked over time.
- [ ] **Hardening from the milestone 3 audit** (low findings):
  - Integration files: reject a relative `XDG_CACHE_HOME`, check that the directory and its parents belong to the user and are not writable by others, and open files without following symbolic links.
  - Ask before pasting several lines when the application has not enabled bracketed paste.
  - Selecting text on a fold summary selects the hidden first line; make summaries unselectable or select the whole fold.
  - Alt+click is a window-dragging gesture on many Linux desktops; the command palette copies the last command, but there is no other way to copy an older block's command (a context menu).
  - bash 5.1+: elements of an array `PROMPT_COMMAND` after the first run after Woop's prompt hook.
  - End-to-end tests for fish and for PowerShell 7 with a profile that defines its own prompt.
  - Cache fold positions between snapshots, and walk only the view in `visible()`.
- [ ] **Hardening from the command editor review** (low findings):
  - Without bracketed paste, tabs pasted into the editor trigger the shell's completion when the text is sent; replace them with spaces in that case.
  - Output that switches to the alternate screen while the user types turns the editor off; the keys after it go to the shell on their own. Keep the editor's keys until the user acts when it turns off with text in it.
  - The panel counts logical lines, so a long wrapped line scrolls inside one row, and Up on the second row of a wrapped first line walks the history. Use the widget's visual lines.
  - While the editor is active and focused, its caret blinks by redrawing twice per second at an idle prompt; measure the cost, or draw a caret that does not need it.
  - Alt with a letter types the letter in the editor; consider ignoring it, as the shell's Alt shortcuts do not apply there.
  - `Terminal::screen` takes about 90 µs at 50x200 but 700 µs at 100x300 (three times the cells, eight times the time); find out why.
- [ ] **Hardening from the mark token review** (low findings):
  - bash and zsh keep the token in `PS1`; a configuration that exports `PS1` passes it to programs. Print the marks from the prompt hooks instead.
  - Consider taking the token's bits from the operating system directly instead of relying on `RandomState`.
- [ ] **Hardening from the tabs and splits review** (low findings):
  - `Session::spawn` still accepts unsigned marks; make the scanner reject marks until a token is set, with an explicit choice for sessions without integration.
- [ ] **Hardening from the shortcuts review** (low findings):
  - Shortcuts that are taken first by the fixed keys (Ctrl+Shift+Insert, Ctrl+Shift+Page Up) never run; report them as configuration errors. Report macOS Option+character shortcuts instead of ignoring them silently.
- [ ] **Hardening from the working directory review** (low findings):
  - Checking that the directory exists runs on the interface thread; a hung network mount freezes the window when a tab opens. Check it off the thread with a timeout, and fall back to the default directory if starting there fails.
  - On Windows, a shell started inside a directory could load libraries planted there (the current directory is in the library search order). Not demonstrated; consider starting the shell elsewhere and changing directory once it runs.
- [ ] **Hardening from the configuration review** (low findings):
  - Unix: also require the configuration file and every directory above it to belong to the user (or root), refuse writable ancestors without the sticky bit, and treat a failure to check a directory as a refusal.
  - Windows: check the owner or access rights of the configuration file instead of assuming `%APPDATA%` is private (it can live on a network share).
  - Stop the configuration watcher thread when nothing listens any more.
- [ ] **Hardening from the milestone 5 audit** (low findings):
  - The window's tab, focus, close-request and palette-target bookkeeping is tested only through small pure functions; move it into a type that can be tested without starting sessions.
  - Each pane keeps up to 10,000 lines of history (about 60 MB at 200 columns when full), so several panes multiply it with no overall limit; consider a window-wide budget, a smaller history for hidden tabs, or a setting.
  - Several flooding panes each take a full pump budget before a key is handled (about 12 ms per round with 4 panes at 100x300); give the focused pane priority or share one budget per frame.
  - The emulator formats every byte of an OSC 133 mark for a debug message it never prints, which caps mark-heavy output at about 30 MB/s; consider not feeding complete marks to it, checked against its parser.
  - The configured shell is looked up in `PATH` on the interface thread for every new pane (up to 26 ms for a bare name not found); resolve it once per configuration load.
  - "Copy last command's output" clears the selection it makes, contradicting its comment; "Copy selection" from the palette ignores a selection in the command editor.
  - Without shell integration, palette commands that need it give no feedback (the notice is drawn on the hidden editor panel).
  - Dead code: the palette's own entry in `run_command` and the `Char(' ')` key in `bindings.rs` can never be reached.
- [ ] **Hardening from the completions review** (low findings):
  - Unix: also require the shell's history file to belong to the user, refuse symbolic links and directories others can write, and open it without blocking (a pipe swapped in between the check and the open blocks the reading thread).
  - Listings stop after 10,000 entries before matching, so a match further on in a very large directory is not offered; filter while reading instead.
- [ ] **Hardening from the command specifications review** (low findings):
  - Unix: git and SSH lookups check that a file is regular before opening it, so a pipe swapped in between blocks that pane's completion thread (later Tabs go to the shell); open without blocking and check the open file instead.
  - The nesting check before parsing a specification can be fooled by `'''` strings, quoted header keys and dotted keys; the TOML parser's own recursion limit still refuses such files (checked at 20,000 levels on a 2 MiB stack). Make the check exact, with tests for those inputs.
- [ ] **Hardening from the milestone 6 audit** (low findings):
  - Tab accepts the chosen entry while Shift+Tab moves up; after a shared beginning is inserted, a second Tab inserts the first entry. Consider Tab moving down and Enter accepting.
  - The specification walk does not skip `NAME=value` and wrappers (`sudo`, `env`), cargo's and rustup's `+toolchain`, or complete `--option=value`; an unknown option that takes a value stops subcommand matching.
  - Only the cursor's line is read, so on a continued line of a multi-line command the first word of that line is taken as the command.
  - The list stays open, hidden, when the pane loses the focus; close it then.
  - gh `auth login` uses `-h` for the host name, which hides the global `-h, --help` there.
  - History matching walks every entry when many match but few differ (360 µs at worst); parsing a history file allocates twice per command; up to 256 user specification files of 64 KiB each are accepted with no total limit.
- [ ] **Hardening from the milestone 7 audit** (low findings):
  - The marks in result chips are shaped with fallback fonts, whose advance can differ from a cell; draw the mark in its own cell and the rest with the grid's font.
  - Completion labels count characters, so wide characters take twice the width counted and are cut early; measure them as the emulator does.
  - `view::used_rows` walks the screen again after `Terminal::screen` copied it (up to 43 µs on a blank 100x300 screen); find the last used row while copying.
  - A command that hides the cursor can make the output shift by a row when the cursor shows again.
  - The tab strip, and its `+`, appear only with two or more tabs.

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
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: copied commands now match what is displayed and cost bounded work per mark; blocks are identified by stable ids; folds near the top of the scrollback, scrolling and jumping with folds; per-frame cost with many collapsed blocks; bash keeps the exit status for the user's `PROMPT_COMMAND` and leaves a user's DEBUG trap alone. Low findings are listed in the quality track.
- [x] **4. Editor-like input.**
  - [x] Command editor at the prompt: multi-line text with a free cursor, mouse and keyboard selection, copy, cut and paste; Enter runs, Shift+Enter breaks the line; in-memory history on Up and Down; Tab and Ctrl+R hand off to the shell's own completion and history search ([ADR 0016](adr/0016-command-editor-at-the-prompt.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: keys are decided when handled, so keys typed just after Enter reach the shell as typed and focus is never lost; only keys that keep the shell's line empty reach it from the editor; AltGr characters are typed instead of running shortcuts; the editor's text is bounded (a long single line made every key slow); the panel shrinks only at a new prompt; clearer panel states ([ADR 0017](adr/0017-command-editor-key-handling.md)). Low findings are listed in the quality track.
- [x] **5. Workspace.**
  - [x] Tabs and split panes: each pane runs its own shell with its own command editor; new tab, close pane (asking again when a command is running), next and previous tab, split right or down, move the focus, drag the splits ([ADR 0019](adr/0019-tabs-and-split-panes.md)).
  - [x] Command palette (Ctrl+Shift+P, Cmd+Shift+P on macOS): search and run tab, pane, block, clipboard and configuration commands; while it is open no key reaches a shell.
  - [x] TOML configuration with live reload: font, shell, colours and two built-in themes ([ADR 0020](adr/0020-toml-configuration.md), [configuration](configuration.md)).
  - [x] Configurable shortcuts: the `[keys]` table gives any palette action a shortcut or removes it, with the platform's copy and paste keys fixed ([ADR 0021](adr/0021-configurable-keybindings.md)).
  - [x] New tabs and panes start in the focused pane's directory, which the shell reports in its signed prompt marks ([ADR 0022](adr/0022-working-directory-from-signed-marks.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: the shell integration, and its token, load only with shell arguments known not to keep the scripts from running (a login bash, for example, left the token exported to every program); bash reads the integration before its own options; on Unix a configuration directory others can write is refused before the file is opened, so a planted pipe cannot block the window; "Close pane" from the palette can be confirmed, and the notice names the shortcut in effect; palette commands for a pane do nothing once that pane has closed; a configured shell that cannot start falls back to the default shell with a notice, instead of closing the window; a prompt without a usable directory forgets the previous one; bash and zsh encode the directory only when it changes, without a subshell (a prompt took 13 ms in Git Bash, now under 1 ms); panes in hidden tabs no longer take a snapshot of their screen on every output. Low findings are listed in the quality track.
- [x] **6. Completions.**
  - [x] History and path completions: Tab in the command editor completes paths from the shell's directory and commands from the history (Woop's own and the shell's history file, read only), in a list over the grid; with nothing to offer it hands off to the shell as before ([ADR 0023](adr/0023-history-and-path-completions.md)).
  - [x] Command specifications: subcommands, options and argument values for `git`, `cargo`, `rustup`, `npm`, `docker`, `kubectl`, `ssh`, `scp`, `gh` and `pip`, and the user's own in TOML; git refs and SSH hosts read from files, never by running a program ([ADR 0024](adr/0024-command-specifications.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: on Windows, completion no longer follows symbolic links (in listings and repositories) that could point at a network share and offer the user's credentials, and git names must be valid ref names; one stricter definition of characters that display misleadingly, also applied to history commands (which keep their tabs); bash on Windows completes paths and git values (its `/c/...` directory is converted); a single completion of the word is inserted even when history also matches, and a quoted shared beginning is not inserted; a late list lets Enter run the command, a late empty result no longer hands the line to the shell, and any edit closes the list; specifications can give later arguments their own kind (`rest`), and arguments after `--` complete as paths; docker's top-level options are no longer offered after its subcommands; the bundled specifications are parsed once and not on the interface thread, and path matching no longer allocates per entry; property tests for command lines, quoting, history files, repository and SSH files and specification files, and a test that runs the real shells on quoted names ([ADR 0025](adr/0025-completion-refinements-from-the-milestone-6-audit.md)). Low findings are listed in the quality track.
- [x] **7. Interface design.** One design pass over the whole interface once its features are in place: how the command editor relates to the prompt and the blocks (today it sits far from the prompt on a mostly empty screen, its marker is small and faint, and the panel does not read as part of the current block), blocks, tabs, panels and the default theme.
  - [x] The output sits just above the command editor while the screen is not full, and the editor's panel reads as part of the current block: the waiting prompt's bar runs into the panel, on a raised background, with a clearer marker ([ADR 0026](adr/0026-output-above-the-command-editor.md)).
  - [x] One visual language for the rest of the window: tabs on a raised strip with a `+`, block results as tinted chips (✓, ✗ with the exit code, ● running), the completion list as a card with aligned columns and a key hint, the command palette as a centred card over the dimmed window with shortcuts as keycaps, and notices as slim banners in the warning colour ([ADR 0027](adr/0027-one-visual-language-for-the-window.md)).
  - [x] Default theme: deep ink with a teal accent and crisper colours, chosen from three palettes drawn on the new interface; the light theme takes the same accent ([ADR 0028](adr/0028-default-theme-deep-ink-with-a-teal-accent.md)).
  - [x] Milestone audit: security, performance and general reviews, long robustness runs. Fixed: selecting the blank rows below the output no longer moves it, and drags stop at the last row shown; inverse and decorated blanks count as used; the output makes room for an open completion card, so the prompt stays in view; clicks above the output no longer act on the first block; the pane draws again when its focus changes; notices stay on one line; long completion labels end in an ellipsis and are no longer copied on every view; the palette's hover is lighter than its choice; darker success, failure and accent colours and firmer faint text in the light theme ([ADR 0029](adr/0029-interface-refinements-from-the-milestone-7-audit.md)). Low findings are listed in the quality track.
- [ ] **8. Assistant.** Optional AI providers (own API key or local model), off unless configured. Moved after the interface design so that milestone 7 designs the interface of the features already in place; its panels are designed when it is added.
- [ ] **9. Distribution.** Signed installers and packages for each platform, published from CI.
