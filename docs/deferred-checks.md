# Deferred checks

Features land with formatting, clippy, tests and a green CI. The slower checks are done together, in an audit, so that they do not stop the work. Whatever a change skips is listed here, and removed once it is done. The audit is due before a release, and before a milestone is marked done.

## Run by the script

`scripts/audit.sh` runs all the tests in debug and release, the dependency audit and long robustness searches, and leaves a report in `target/audit-report`.

## Pending reviews and measurements

- **Symbol shaping (ADR 0034):** the fixes to the second review's findings were not reviewed; frame times in the real window were not measured.
- **Agent state (ADR 0033):** notices and directories through the shaping budget were not reviewed; scanner throughput after the review fixes was not measured.
- **Attention, names and width of the sidebar:** security review (keys while renaming must not reach a pane; attention derived from output), and the cost of `follow_attention`, which runs on every message, output included.

- **Studio interface (ADR 0035):** reading the git branch at each prompt; block actions (a command brought back to the editor comes from the screen); draw cost of the new block drawing and icons; contrast of secondary text in both themes; the block label is now drawn without fallback fonts.

- **`rfd` 0.18:** evaluated by reading its source and with `cargo deny`; the security review agent was not run. Release binary size was not measured.
- **Folder picker:** a chosen folder runs a quoted command in the shell: security review.

- **Settings (ADR 0036):** security review of writing the configuration file and of what a program on the line of an agent or shell can be; contrast of the new themes.

- **Search (ADR 0037):** the cost of one search over a full scrollback, and of marking matches and reading the strip on each refresh, in release; robustness properties for `Terminal::find`.

- **Editor colours and suggestions (ADR 0038):** time per key with a long line and a full history, in release; contrast of each theme.

- **Remembered sessions (ADR 0039):** security review of reading and writing the state file; start time with many sessions.

- **Prompts (ADR 0040):** cost of reading the last command and of the prompt cells on each refresh, in release; the waiting prompt hidden with custom prompts of each shell.

- **Installer:** security review of the scripts.

## Pending manual tests

- The badge `needs you`, the jump to the next session that needs the user, and the taskbar mark while the window is in the background, on each platform.
- Renaming by right click, shortcut and palette; typing must not reach the shell.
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
