# 0053. What is shown is what acts

- **Status:** Accepted; in part replaced by [0056](0056-after-the-final-review.md)
- **Date:** 2026-12-01

## Context

Low findings about the grid, its blocks, the search and the notices, closed together before the first release.

## Decision

- **The search reads lines, not rows.** A match that goes on in the next row is found, marked in each of its rows and selected whole. It is read character by character, remembering as many places as the text searched for has, so that a line of any length costs nothing more.
- **The summary of a collapsed block is selected whole**, as what it stands for, also when a drag comes to it from above or below.
- **The output does not move when a program hides the cursor**: the row of the cursor counts as used either way.
- **The rows of a prompt that is not drawn show the history** at the bottom of the scrollback, at most four and only if the screen is otherwise full: after it was cleared nothing comes back. They are drawn, not part of the screen.
- **A prompt stands back only while its end is what was printed.** Output that writes over it is drawn as it is.
- **The actions of a block act only where they are drawn**, so a click does nothing if output moved under a still pointer. Panes narrower than three times the actions show none.
- **Notices have a part of the window of their own**, always there: one that comes or goes rebuilds nothing. If a session that is being renamed ends, a notice says so; the keys stay until Escape or Enter.
- **The search, renaming, the palette and the list of commands take an input method**: a widget that draws nothing asks for it and passes on what it writes, as a key would.

## Alternatives considered

- **Joining the rows of a line before searching.** A line can be as long as the scrollback.
- **Another gesture to copy a command on Linux**, where Alt+click moves windows: the action on the block's row does it.

## Consequences

- A match that begins above the view is not marked in it.
- After a resize, a prompt whose end is in another column does not stand back.
- Taking a snapshot costs about 3 µs more with 25 blocks in view (80 to 83 µs at 50x200). Searching 10,000 lines takes 12% less.
- The window of an input method is placed about where the text is.
