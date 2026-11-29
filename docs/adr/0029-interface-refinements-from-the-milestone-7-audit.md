# 0029. Refine the interface after the milestone 7 audit

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

The end-of-milestone audit of the interface design ([ADR 0026](0026-output-above-the-command-editor.md), [ADR 0027](0027-one-visual-language-for-the-window.md), [ADR 0028](0028-default-theme-deep-ink-with-a-teal-accent.md)) found:
- selecting the blank rows below the output counted them as used, so the output jumped to the top while being selected (also when clicking a running command's bar);
- the completion card covered the prompt it completes, now that the output sits at the bottom;
- clicks in the empty space above the output acted on the first row's block;
- inverse or underlined blanks, which are drawn, could be shifted out of view;
- multi-line notices wrapped under a one-line bar;
- the light theme's chips and faint text fell below comfortable contrast.

## Decision

- **What counts as used.** A row is used if it holds text, a coloured background, or an inverse, underlined or struck-through cell, or the cursor. A selection does not count. A drag past the bottom stops at the last row shown.
- **Room for the completion card.** While the card is open in the focused pane, the output is drawn higher by as many rows as the card covers (`editor::card_rows`), so the prompt stays in view above it. The shift is a pure function, `view::grid_shift`, tested on its own. The pane draws again whenever the shift or its focus changes, so the waiting prompt's bar also follows the focus.
- **Clicks above the output.** Above the first row drawn, nothing is under the pointer. A click there only starts a plain selection, from row 0. It never acts on a block's bar or selects a word or line.
- **Notices on one line.** Each notice is one line, as tall as its bar. Line breaks become spaces, and a message longer than the window is cut at its edge. The command editor's own notices use the warning colour too.
- **Labels.** Completion labels longer than the column (40 characters) end in an ellipsis, so two long names never look the same without a sign. Labels and descriptions are borrowed, not copied, on each view. The palette's hovered entry is lighter than its chosen one.
- **Light theme.** Success `#1a7f37`, failure `#b42318` and the teal accent `#0a6e74` are darker, and faint text is mixed 70/30 instead of 60/40 with the background, in both themes. Chips and faint text on raised surfaces are then readable on white.
- **The tab strip.** It appears only with two or more tabs, as before. Its `+` is a quicker way to open a new tab once there are several; the shortcut and the palette open the first one.

## Consequences

- Selecting, completing and clicking no longer move or misread the output. The output moves up while the completion card is open, and back down when it closes.
- Faint text is slightly brighter in the dark theme.
- Still open, and recorded in the roadmap:
  - the marks in chips are shaped with fallback fonts, whose advance can differ from a cell;
  - wide characters count as one cell in completion labels;
  - `used_rows` walks the screen a second time after the snapshot;
  - a command that hides the cursor can make the output shift by a row when it shows again.
