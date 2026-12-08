# Deferred checks

Features land with formatting, clippy, tests and a green CI. The slower checks are done together, in an audit, so that they do not stop the work. Whatever a change skips is listed here, and removed once it is done. The audit is due before a release, and before a milestone is marked done.

## Run by the script

`scripts/audit.sh` runs all the tests in debug and release, the benchmark of the core, the dependency audit and long robustness searches, and leaves a report in `target/audit-report`.

## Done

- 2026-11-30: audit of milestones 8 to 11 (security, performance and general reviews, long runs). What it left is in the roadmap.
- 2026-11-30: measured again after the fixes, without a window (release, Windows, three rounds, against `d0f11f8` and the audited `3ebccbf`). Ordinary refreshes are within noise. A frame with 32 sessions takes 7.0 to 9.5 ms to pixels, between the old 6.0 to 7.8 and the 11.9 to 20.4 that were found, and 0.39 ms to its draw list against 0.36 and 0.59. The worst search went from 115 to 17 ms, and an ordinary one from 5.7 to 6.6 over the whole scrollback.
- 2026-11-30: the real window (Windows, 144 Hz, 1100x700, font 18, unfocused, `2552ed8` against `d0f11f8`). From a message to its presented frame: 1.0 ms in the editor (was 0.7) and 1.7 ms for an echo (was 1.35), without the keyboard and the screen. Frames under a flood: 6.94 ms, 99% under 7.7, as before. First frame at about 0.41 s (was 0.40). Idle: no processor time measured. Memory, private: 148 MB (was 136), 228 with eight sessions (was 216).
- 2026-12-01: audit of `8395d0a` (the fixes of ADR 0056) on Windows: all ten steps passed, 20,000 cases for each property in debug and release.
- 2026-12-01: security review of the fixes of ADR 0056; its findings are in ADR 0057.
- 2026-12-01: security review of the release workflow (ADR 0058); its findings were fixed with it.
- 2026-12-02: audit of `419c906` (the fixes of ADR 0057, terminals opened one at a time) on Windows: all ten steps passed, 20,000 cases for each property in debug and release.
- 2026-12-02: security review of the fixes of ADR 0057 and of opening terminals one at a time. Nothing critical, high or medium. Its two low findings were fixed: completion leaves to the shell a command with `$'...'`, `$(` or backticks before the cursor, where a quote may be open that Woop does not see; and the bound on repetitions is also tested with output read 1, 7 and 13 bytes at a time.
- 2026-12-02: `cargo-deny` 0.22.2, the newest, in CI and by hand: its changes are stricter checks of what it reads; all four checks pass.

## Pending reviews and measurements

- Before each release: newer versions of `cargo-deny`, which nothing proposes (ADR 0045).
- A person tries the packages of a release before it is published, and the macOS and Linux ones once (ADR 0058).

## Pending manual tests

- The sidebar of ADR 0060: agent cards and their states, the order when one needs you, the filters and their counts, the search (typing, Enter, Escape, a click on a session, a click elsewhere, an input method), the menu's dots on a card, and a narrow sidebar.
- Archived sessions (ADR 0061): archiving from the menu, also while something runs; the list at the bottom of the sidebar, opening one again (a deleted folder, an agent no longer installed) and forgetting one; after restarting, also with remembering sessions off.
- The window on Windows 11 (ADR 0062): rounded corners and the shadow, no line along the top, square when maximized, snapped to a side, also at 125 and 150 percent; on Windows 10, square corners.
- The edges of blocks (ADR 0063): running, passed, failed and without a result, in each theme; a long output scrolled so the prompt is above; collapsed blocks, splits and the search over them.
- The composer (ADR 0064): the accent line and mark with and without the keyboard, in splits; the result of the last command (passed, failed, a shell without the integration); the key hints and a message over them; wrapping, the grey suggestion and the completion list lined up with the text; an input method.
- The settings in cards (ADR 0065): every section in both themes and a narrow window, the icons at 100 and 200 percent, recording a shortcut, adding and removing an agent, the errors of specifications.
- The six themes of ADR 0066 in the window, the settings and the editor, with real programs (git, a test run, an editor); the height of a row at 1.2, 1.4 and 1.6, changed while a program runs.
- The details of ADR 0067: the corners of every panel, menu and control; the cursor in a pane that takes the keys, in another pane, with a menu open and with the window in the background; the welcome on a first start (with no `state.toml`), picking themes there, closing it each way, and that it does not come back.
- The bundled grid typeface (ADR 0059) at 100, 125, 150 and 200 percent on each platform: sharp, evenly spaced, bold in the headers of blocks, and characters it lacks (accents of other scripts, symbols) drawn by the system's fonts. The rounder corners of rows, cards and the editor.

- Opening several remembered sessions: the one that was shown comes first, and the order is kept; closing the window meanwhile. Many panes, whose history gets shorter.
- An input method in the search, the palette, the list of commands and when renaming; a match over two rows; selecting a collapsed block; the rows above a prompt in the editor; a notice during a drag.
- The completion list with Tab, Shift+Tab and Enter; a long wrapped line in the editor, with Up and Down; the notice of a shortcut that never runs; the fields of the settings while the file is changed by hand.
- A command of several lines from the editor in PowerShell, also after printing the sequence of the bracketed paste mode.
- The question before a paste, in `cmd.exe` and in a program that reads lines: how it looks in both themes, Enter at once and held, Escape, both buttons, a click outside, and many and very long lines.
- Copying from the palette what is selected in the editor and an output; the notice of a pane without the integration.
- Typing while a session ends by itself, and Escape held on each panel. A shell or agent that is an alias of the system's store, and one that is a batch file.
- A network drive that does not answer: opening a session in it, with it in `PATH`, and the folder picker.
- Holding Enter when choosing in the palette, in the list of commands and after a name: nothing written in the editor runs, and Enter works again once released.
- The Completions page of the settings: reading the files again after changing one, and copying the folder's path.
- Desktop notifications, with Woop installed: the text and the icon, clicking one (also with the window minimized, and after its session ended), the option off, and that the installer registers and removes the identity.
- The list of commands: its shortcut, every key, clicking a row and the filter, clicking outside, and that nothing typed there reaches the shell.
- Ctrl+C while a program floods the window on Windows: how long what was already printed goes on being drawn.
- The badge `needs you`, the jump to the next session that needs the user, and the taskbar mark while the window is in the background, on each platform.
- Renaming from the menu, by shortcut and from the palette; typing must not reach the shell.
- A sidebar with more sessions than fit.
- Dragging the sidebar's edge, also letting go outside the window.
- The studio interface (ADR 0035): moving, resizing, maximizing (the taskbar must stay visible) and closing the window on Windows and Linux; the native title bar on macOS; both themes; splits; the completion card; several scale factors.
- The session menu (rename, split, move, close, its place when the list is scrolled), the folder picker on Windows and macOS, and the button that runs the command.
- The settings: every control, shortcut recording on each platform, editing the file by hand meanwhile, and the animations on and off.
- The search, the strip with the command, and going to failed commands.
- The colours and the grey suggestion while typing: its place next to the cursor, Right and Ctrl+Right, long and wrapped lines, changing theme.
- Remembered sessions: names, folders, splits, the sidebar and the window; closing with the button, Alt+F4 and from the taskbar; a folder that was deleted; the option off.
- The tooltips of the buttons and the names of a block's actions, which need the pointer.
- The Windows installer: the shortcut, the icon in the taskbar, the list of installed programs, updating, and uninstalling from that list. It was tried in a folder of its own, without registering.
- The setup for Windows (ADR 0070): the wizard in English and Spanish, the shortcuts, the icon, the list of installed programs, updating with Woop open (it offers to close it), uninstalling, installing over an installation by the script in the same folder, and choosing a folder that holds other files (it must refuse it).
