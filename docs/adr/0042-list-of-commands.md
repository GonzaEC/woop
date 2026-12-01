# 0042. List the commands of a terminal

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

Going to an earlier command meant stepping from one to the next. The strip that keeps the command in view ([ADR 0037](0037-search-and-sticky-commands.md)) did not say where it ran or how it ended. Three drawings were compared: a window in the centre, a panel on the right and a list that opens from the strip.

## Decision

- **A window in the centre** (Ctrl+Shift+O, Cmd+Shift+O on macOS) lists the commands of the focused pane, newest first, with their directory, exit code and duration. Typing filters by every word; Tab leaves only those that failed.
- **Choosing one moves the view** to it and expands it. Nothing is typed or run.
- **The list is taken when it opens.** Output that arrives meanwhile causes no work in it. Only the rows in view are prepared for drawing, within the budget for symbols ([ADR 0034](0034-bound-the-shaping-of-symbols.md)), and their text is cleaned of characters that would make it read differently.
- **Each block keeps the name of the directory of its own prompt**, read from the signed mark ([ADR 0022](0022-working-directory-from-signed-marks.md)): at most 64 characters, shared with the block before it when it is the same.
- **The strip** also shows the directory and the result.

## Consequences

- It searches the start of each command, up to 80 characters, and not its output, which the search does.
- A panel would stay in view, but takes width from the terminal and has work to do on every output.
