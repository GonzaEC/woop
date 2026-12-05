# 0066. Six more themes, and the height of rows as a setting

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

Woop came with five themes: Dark, Ink and Dusk, dark; Light and Paper, light ([ADR 0028](0028-default-theme-deep-ink-with-a-teal-accent.md), [ADR 0036](0036-settings-write-the-configuration.md)). The height of a row was fixed at 1.4 times the font size ([ADR 0059](0059-a-typeface-for-the-grid.md)).

For the visual polish of milestone 14, six themes were drawn, with three heights of a row, and the user chose all of them. Ligatures and the spacing of letters were left out: the grid draws each character in its own cell, which keeps drawing fast, and ligatures would mean shaping runs of text on the path that is drawn the most, with new measurements.

## Decision

- **Six more built-in themes**, each with its 16 terminal colours and its colours of success and failure:
  - dark: **Forest** (green-black, a moss accent), **Mist** (cool slate, a lavender accent), **Ember** (warm charcoal, an amber accent) and **Midnight** (pure black, for the most contrast);
  - light: **Frost** (cool, a blue accent) and **Sage** (soft, a hint of green).

  They pass the same test of contrast as the others, for every text on every surface; the accents and the failure colour of the light ones were darkened until they did. The gallery of the settings shows them all.
- **The height of a row**, `font.line_height` in the configuration, from 1 to 2 times the font size, 1.4 by default. The settings offer 1.2, 1.4 and 1.6; the file accepts any value in the range, and refuses others with a reason, as it does the font size. The grid, the editor and everything measured from a cell follow it.

## Alternatives considered

- **Ligatures.** They need the grid to shape runs of characters instead of single cells: a change of the drawing path, to be measured on its own if it is ever wanted.
- **A free number for the height in the settings.** Three steps cover what people choose; the file allows the rest.

## Consequences

- Eleven themes, seven dark and four light.
- A row's height changes how many rows fit, so the shell is told the new size, as when the font size changes.
