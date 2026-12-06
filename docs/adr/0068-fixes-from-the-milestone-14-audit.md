# 0068. Fixes from the milestone 14 audit

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

Milestone 14 polished the interface ([ADR 0059](0059-a-typeface-for-the-grid.md) to [ADR 0067](0067-one-shape-a-steady-cursor-and-a-first-welcome.md)). Its audit ran a security review, a performance review, a general review and the long robustness runs. The security review found nothing critical, high or medium. The general review found two medium problems, both in the search of sessions. The performance review found two medium ones. Some low findings were cheap to fix with them.

## Decision

- **The search of sessions ends when the sidebar goes or a session opens from it.** Hiding the sidebar (its button or its shortcut), opening a terminal or an agent, or opening an archived session now ends the search. Before, the search could stay open with the sidebar hidden, taking every key into a field no one could see, or keep the keys away from the session just opened.
- **An archived session's folder is looked for off the window's thread.** Opening an archived session asks, on a thread of its own, whether its folder is still there, and opens it when the answer comes. Before, the window waited for the answer, up to a second for a drive that does not reply, as [ADR 0061](0061-archive-sessions.md) meant to avoid.
- **The rows of a long line in the editor are laid out once per change.** The editor lays out a line to know where its rows start; with the bundled typeface this costs three to four times what it did, and the same line was laid out more than once for one key. The last few lines laid out are kept, by their text, width and font.
- **An archived session is chosen by what it is, not by its place.** A click to open or forget one carries the session itself, so that a click meant for one never acts on another that took its place in the list.
- **An archived entry that cannot be read is left out alone.** Before, one such entry in `state.toml` made Woop forget everything it remembered.
- **A Woop that was used before the welcome existed does not welcome its user again.** A `state.toml` with sessions or a window but no `welcomed` counts as one where the welcome was seen, as [ADR 0067](0067-one-shape-a-steady-cursor-and-a-first-welcome.md) intended.
- **Searching the sessions builds no text while nothing is searched.**

The other low findings are listed in the roadmap.

## Consequences

- A session opened from the archive appears a moment after the click when it had a folder.
- The editor keeps the row starts of a few lines: at most nine lists of numbers.
