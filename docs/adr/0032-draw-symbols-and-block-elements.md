# 0032. Draw symbols with fallback fonts and block elements as shapes

- **Status:** Accepted
- **Date:** 2026-11-29

## Context

The grid draws runs of text with basic shaping, which only uses the grid's own font. Command-line agents draw much of their interface with characters monospace fonts often lack:
- block elements for logos and bars (`▐▛█▜▌`);
- arrows and marks (`❯`, `⏵`, `✻`, `⚠`).

Every missing character was drawn as an empty box, so an agent's screen looked broken.

## Decision

- **ASCII stays fast.** Runs of ASCII cells sharing colour and font are drawn as before, in one call each with basic shaping.
- **Other characters, one cell at a time.** A cell holding a character outside ASCII is drawn on its own, at its cell's place, so it can never shift the cells after it:
  - **Block elements** (U+2580 to U+259F) are drawn as rectangles that fill exactly the part of the cell the character stands for: halves, eighths, quadrants, and the three shades as translucent fills (`block_rects`). They then join seamlessly whatever the font.
  - **Anything else** is shaped with fallback fonts, so a character the grid's font lacks is taken from another installed font.
- Wide characters were already drawn on their own and still are.

## Alternatives considered

- **Fallback fonts for every run.** This is simpler, but advanced shaping costs more than basic shaping. Most output is ASCII and does not need it.
- **Bundling a font with every symbol.** It would draw the same on every machine, but it adds megabytes to the binary, and still could not cover what agents may print.

## Consequences

- Agents' logos, bars and marks are drawn as intended.
- Text with many non-ASCII characters (accented words, box drawing) is drawn with more, smaller calls. The drawing is cached between snapshots, so the cost is paid only when the screen changes.
- Box-drawing lines (U+2500 to U+257F) still come from fonts, and may show small gaps between cells with some fonts. They could be drawn as shapes too.
