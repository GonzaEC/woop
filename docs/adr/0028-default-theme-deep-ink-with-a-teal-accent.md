# 0028. Make the default theme deep ink with a teal accent

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

The interface design milestone gave every part of the window one look ([ADR 0026](0026-output-above-the-command-editor.md), [ADR 0027](0027-one-visual-language-for-the-window.md)). That look uses only a handful of theme colours:
- the background and text, from which the raised surfaces are derived;
- the accent (`cursor`), for the editor, the shown tab and the chosen entry of a list;
- the selection;
- success and failure, for block results;
- the theme's yellow, for notices.

The dark theme those parts were drawn with was a cool grey with a soft blue accent and pastel colours. With the new parts, its low contrast made the accent and the raised surfaces hard to tell apart from the background.

Three palettes were drawn on the new interface and compared: the existing one, a deep ink with a teal accent, and a warm charcoal with an amber accent.

## Decision

- **Dark, the default.**
  - The background is a deep ink (`#0e1116`) and the text a cool light grey (`#d8dee9`).
  - The accent is teal (`#3ddbd9`) and the selection a dark teal (`#1d3b4a`).
  - The ANSI colours are crisper and more saturated: green `#57d38c`, red `#ff6b7a`, yellow `#f2cc60`, blue `#58a6ff`, magenta `#d2a8ff`, cyan `#3ddbd9`, plus their bright variants. Success and failure use the green and red.
- **Light.** It keeps its colours, except for the same accent family: a teal dark enough to read on white (`#0b7f86`) with a light teal selection.
- The configuration's `[colors]` keep working as before: any colour can still replace the theme's own.

## Alternatives considered

- **Keeping the existing palette.** It is familiar, but it has the least contrast of the three, so the accent and the raised surfaces barely stand out.
- **A warm charcoal with an amber accent.** It is easier on the eyes at night, but the amber accent is close to the yellow used for notices. Notices would then need another mark.

## Consequences

- The editor, the shown tab, the chosen entries and the result chips stand out more against the background. The teal accent cannot be mistaken for success, failure or a notice.
- Users who liked the previous colours can set them in `[colors]`. The theme's name stays `dark`.
