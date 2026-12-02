# 0057. After the last look

- **Status:** Accepted
- **Date:** 2026-12-01

## Context

Two reviews looked again at the fixes of [ADR 0056](0056-after-the-final-review.md), comparing them with the bare emulator in 200,000 random cases cut in every way, and with real bash. They found no way for output to slip past the filter, and four medium findings: two in what 0056 changed, two older.

## Decision

- **A run of one character goes on from one piece of output to the next.** The guard started each piece afresh, so a shortened repetition, or any piece after a split, could always write 64 characters more: in insert mode, a row moved each time.
- **A repetition is shortened up to 31 separators**, where the emulator's parser still acts on it, from 29 before.
- **Room comes only with the bytes received**, not again with the end of a character cut in the last read.
- **The screen counts as cleared only on the main screen**, with the length of the history at that moment: clearing the alternate screen, or going to it in the same read, brought back what had been cleared.
- **After a reflow, rows above the screen are hidden until new ones are printed**, also when it happened on the alternate screen: which rows were cleared is no longer known.
- **No completion inside a quote opened in a line above.** What is inserted is quoted for a word that stands alone, which inside that quote protects nothing; Tab goes to the shell.
- **A pane keeps its size when the window has none**, as a minimised one: otherwise no pane counted as laid out, and each kept all of its history.
- **Ctrl+M and Ctrl+J count as released**, like Enter, so they can confirm what they asked about.

## Alternatives considered

- **Charging a shortened repetition only `count.min(room)`.** It fixes that case and not the others that start a piece.

## Consequences

- A repetition with no character between its pieces, in insert mode, costs at most about 190 cells for each byte at 50x200, from 1,300 to 1,800.
- After narrowing or widening a pane that was cleared, rows printed since the clear are not shown above the screen until new ones come.
- This replaces what 0056 says about room to repeat and about rows above the screen.
