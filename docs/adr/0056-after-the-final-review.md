# 0056. After the final review

- **Status:** Accepted; in part replaced by [0057](0057-after-the-last-look.md)
- **Date:** 2026-12-01

## Context

Two reviews looked at everything changed since [ADR 0050](0050-believe-the-paste-mode-only-from-who-set-it.md), attacking it with real files, shells and more than a million cases against the bare emulator. They found no way for output or keys to reach a session they were not for, and that leaving marks out changes nothing. They did find that the bounds of [ADR 0051](0051-close-the-security-list.md) could be gone around, and mistakes in what came after.

## Decision

- **Output reaches the emulator in one place**, always through the filter. What ends a sequence makes it act as well: an over-long one that was cut short, or one a mark came after, set titles and links uncut (270 MB for 86 KB of output).
- **Room to repeat characters comes only with bytes**: 64 cells for each one received, up to eight screens or 65,536 cells. It was given again for each piece, and output can cut itself into pieces. Inserting costs what it moves, and a mark eight cells. Text, at most one character for each byte of the piece, is never dropped.
- **A long repetition is shortened before the parser**, which goes over every one: its last byte is kept from the parser, and a shorter sequence follows, which cancels it.
- **Completing replaces what was matched**: the word comes from the same reading of the lines as the names that match it.
- **The editor's rows come from the real width of the pane**, in pixels, and a line with tabs is always laid out.
- **Panes keep less history only if it is needed for a second**, and those that were not laid out yet do not count.
- **Rows above the screen are shown only if they were printed since it was last cleared**, whole or from its first cell.
- **Enter confirms only after it was released**, so that one held down does not answer a question nobody read.
- **Sessions still to be opened are remembered in their place**, also if the window closes before they are.
- **A drag from the summary of a block** goes on from where the emulator has it once the history was cut, and ends with the selection.
- **bash**: the integration stands `set -u`, a `PROMPT_COMMAND` that ends in a semicolon, and arrays with any element; before 5.1 only the first one counts, as bash does. **zsh**: the directory a session is given comes before Woop's.
- **Faint text** has a contrast of 4.5 for details, 3 for prompts and 2.9 for suggestions in every theme, checked by a test.

## Alternatives considered

- **Putting the emulator in a type that hides it.** The same effect as one method, with much more change; a test checks that nothing else feeds it.

## Consequences

- The worst repetition of characters takes 4 to 5 ms for each KiB, from 3.3 s. Clearing the screen again and again is now what costs most: 9 ms for each KiB at 50x200, 28 at 80x400. It is the emulator's own work, cell by cell.
- With bash's `promptvars` off, a command that exports the prompt gets the token. A session without that option is the user's own choice.
- After narrowing a pane so that its prompt wraps, the editor does not stand for it until the next one.
- A composition of an input method that was open in the command editor when a panel is opened with the mouse stays drawn until the next one.
- This replaces what 0051 says about repeating characters, 0053 about rows above, and 0054 about sharing history and remembering.
