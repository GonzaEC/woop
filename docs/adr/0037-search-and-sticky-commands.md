# 0037. Search the output and keep commands in view

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

Finding something in a long output meant scrolling and reading, and while scrolling the command it belongs to was out of sight. Output decides how much there is to walk, so nothing it triggers may walk the scrollback.

## Decision

- **The user's keys search; output never does.** Each key in the search walks the screen and the scrollback once and selects one match. The count is that of the last walk: output that arrives meanwhile does not change it.
- **Marks on the screen only.** What the screen shows is searched when it is drawn, so its matches are always right.
- **The current match is the selection**, which the emulator already keeps in place while text scrolls, and which can be copied. A match in a collapsed block expands it.
- **Plain text, whatever its case**, row by row. There are no patterns, whose cost a crafted output could make large.
- **The command of the first block in view** is kept on a strip at the top once its prompt scrolled away. It is the start of what was submitted, noted then, so it costs nothing to read and output cannot rewrite it. Clicking it goes to the prompt.
- **Failed commands** have actions to go to the previous and the next one.
- The search opens with Ctrl+Shift+F (Cmd+F on macOS): Ctrl+F alone belongs to the shell.

## Alternatives considered

- **Regular expressions**, as the emulation library offers: more powerful, but their cost is harder to bound.
- **Updating the count on each output**: a walk over the scrollback that output would trigger.

## Consequences

- Text that wraps from one row to the next is not found across both.
- While the strip is shown it covers the first row or two of the view.
- The search takes every key while it is open.
