# 0044. Keep keys and arguments from going astray

- **Status:** Accepted; in part replaced by [0047](0047-run-only-what-was-checked.md)
- **Date:** 2026-12-01

## Context

The audits left low findings with something in common: what the user typed, or configured, could reach a place it was not meant for.

## Decision

- **Panels keep the keys until the user closes them**, also the menu of a session that ended. Nothing but the user gives the keys back to a shell.
- **The Enter that closes a panel** (the palette, the list of commands, a name) reaches no pane until it is released, pressed anew, or the window gains or loses the focus. Held down, it repeated into the editor and ran what was written there.
- **Batch files** (`.cmd`, `.bat`) take no argument with `& | < > ^ % ! "` or a line break. Windows runs them with `cmd.exe`, which reads the arguments again. The session is refused, with the reason, rather than escaping: the rules depend on what each batch file does with them.
- **Tabs in a command** are sent as four spaces to a shell that has not asked for bracketed paste, where a tab would ask it to complete.
- **`XDG_CACHE_HOME` and `HOME`** count only if absolute when choosing where the integration scripts are written.
- **A notification that falls within the intervals** of [ADR 0043](0043-desktop-notifications.md) waits for its turn, unless the user comes back or the agent no longer asks. This replaces what that record says about it.
- **An agent is removed by what it is**, not by its place in a list that may have changed.

## Consequences

- An agent or shell that is a batch file and needs one of those characters has to be configured with the program it runs.
- A tab inside a command written in the editor, for a shell without bracketed paste, is not kept.
- A notification that waits is shown with the next thing that happens in the window, not by a timer.
