# Deferred checks

Features land with formatting, clippy, tests and a green CI. The slower checks are done together, in an audit, so that they do not stop the work. Whatever a change skips is listed here, and removed once it is done. The audit is due before a release, and before a milestone is marked done.

## Run by the script

`scripts/audit.sh` runs all the tests in debug and release, the dependency audit and long robustness searches, and leaves a report in `target/audit-report`.

## Done

- 2026-11-30: audit of milestones 8 to 11 (security, performance and general reviews, long runs). What it left is in the roadmap.

## Pending reviews and measurements

- Real window: frame times, idle use of the processor, start time, memory, latency of a key. Contrast of secondary text in each theme.
- Cost of the sidebar with many sessions, since its icons are kept.

## Pending manual tests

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
