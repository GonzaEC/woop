# 0030. Show sessions in a sidebar

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Woop is meant for daily work with several shells and command-line agents at once (roadmap milestone 8). A strip of tabs at the top shows only a short title per tab ([ADR 0019](0019-tabs-and-split-panes.md), [ADR 0027](0027-one-visual-language-for-the-window.md)). It says nothing about what each session is doing, has no room for agents and their state, and appeared only once a second tab was open.

Three layouts were drawn and compared:
- a wide sidebar grouped by project;
- a narrow rail of icons;
- a sidebar with agents as cards above a compact list of terminals.

The user chose the last one.

## Decision

- **A sidebar replaces the tab strip.** Each tab is a session in a sidebar on the left, 250 logical pixels wide, on the raised surface of ADR 0027 and separated from the panes by a hairline.
- **Terminals.** Sessions are listed under "Terminals", one line each:
  - a status dot: the accent while a command runs, the failure colour when the last command failed, faint otherwise;
  - a name: the last part of the directory the shell reported ([ADR 0022](0022-working-directory-from-signed-marks.md)), or else the last part of the title its program set, or else "Terminal";
  - a short status: `running`, or `exit <code>`.

  A session's name and status come from its focused pane. They are read from the terminal's state only (`Pane::status`, `Pane::directory_name`), without touching the file system on the interface thread. The shown session uses the selection colour and an accent edge. A `+ Terminal` button at the bottom opens a new session.
- **Agents.** Sessions running command-line agents will be shown above the terminals, as cards with their state and latest notice, once agent sessions exist (the next steps of milestone 8).
- **Shown or hidden.** The `toggle-sidebar` action (Ctrl+Shift+B, Cmd+Shift+B on macOS, also in the palette) hides the sidebar to give the panes the whole window. It is shown when Woop starts. Its width is fixed for now.
- **Tabs stay tabs.** Keyboard shortcuts, splits and closing work as before. The sidebar is another view of the same list.

## Alternatives considered

- **A wide sidebar grouped by project.** It shows the most for every session, but it gives agents no more room than shells.
- **A narrow rail of icons.** It leaves the most room for the panes, but a session's state can only be read from a coloured dot.

## Consequences

- What each session is doing can be seen without switching to it, from the first tab on.
- The sidebar takes 250 pixels of width while shown. It can be hidden with one key.
- The sidebar is rebuilt with the rest of the window on every message. It walks each tab's blocks back to the last finished one, which is bounded by the blocks kept.
