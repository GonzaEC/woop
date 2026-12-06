# 0069. Low findings of the milestone 14 audit

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

The audit of milestone 14 left seven low findings, listed in the roadmap ([ADR 0068](0068-fixes-from-the-milestone-14-audit.md)). They are small, and none touches what program output can do.

## Decision

- **Moving a session follows the list as it is shown.** Move up and Move down trade places with the session listed next to it, with the filter and the search in effect. One that needs the user is listed first whatever its place, so it trades places only with another that needs the user; otherwise the move does nothing, rather than seeming to.
- **An archived session remembers whether the user named it.** `state.toml` keeps `named` for each archived session; a name Woop chose is chosen again when it opens. Files written before keep the old guess: a name is the user's unless it is the agent's, the folder's or "Terminal".
- **An archived agent opened before the installed agents are known waits for them.** It opens, or is reported as not installed, when the first search for agents answers.
- **Enter in an empty search of sessions only ends it.**
- **A theme the welcome cannot save says so in the card**, in the colour of failures, and the theme stays as it was.
- **The editor's label of how the last command ended is made again only when a block starts or ends**, not on every redraw of its pane.
- **An archived session keeps one folder.** Archiving keeps the folder of the pane that had the focus; a session with split panes comes back as one pane. Keeping the splits is left out: an archived session is what it was, not how it was laid out ([ADR 0061](0061-archive-sessions.md)).

## Consequences

- A session in a filtered list moves among those listed.
- `state.toml` has one more key per archived session.
