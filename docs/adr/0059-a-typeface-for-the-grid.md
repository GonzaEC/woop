# 0059. Bundle a typeface for the grid

- **Status:** Accepted
- **Date:** 2026-12-04

## Context

The grid and the command editor were drawn with the platform's monospace font: Consolas on Windows, Menlo on macOS, whatever the system offers on Linux. These look different on each platform. Some, drawn by the interface's text engine without the system's own hinting, look thin and blurred at ordinary sizes, which made Woop look less finished than it is. The interface's own typeface is already bundled (ADR 0035), so it looks the same everywhere.

The visual polish of milestone 14 starts from designs the user chose. The chosen base is JetBrains Mono at 13 points with rows 1.4 times as tall, and rounder corners.

## Decision

- **JetBrains Mono 2.304 is bundled** and is the grid's typeface on every platform, unless `[font] family` names another. It is the variable file (`JetBrainsMono[wght].ttf`), about 300 KB, which holds every weight. It is listed for the text engine as regular and as bold, as Inter is listed as regular and semibold, so that bold text comes from the same file.
- **Its evaluation as a dependency:**
  - It is a font file, read by the text engine Woop already uses. It runs no code, and adds no crate.
  - It is maintained by JetBrains. It comes from the release `v2.304` of `github.com/JetBrains/JetBrainsMono`, and is byte for byte the file in the repository at that tag (`fonts/README.md` has its checksum).
  - Its licence is the SIL Open Font License 1.1, like Inter's. It allows bundling the font with a program, and its text is shipped next to the file.
  - It costs about 300 KB of the binary.
- **New defaults:** font size 13 instead of 14, and rows 1.4 times the font size instead of 1.35.
- **Corners:** rows and buttons are rounded with 8 pixels instead of 6, and panels and cards with 12 instead of 10. Every surface takes its radius from these two values.

## Alternatives considered

- **Keeping each platform's monospace font.** It is what made the grid look different and less sharp on each platform.
- **Other typefaces** (Geist Mono, IBM Plex Mono, Fira Code, Source Code Pro). They were compared side by side in the designs, and JetBrains Mono was chosen.
- **Every weight as its own file.** About 2 MB for the same text, since the variable file holds them all.

## Consequences

- The grid looks the same on Windows, macOS and Linux, and does not depend on which fonts a system has. Characters the typeface lacks are still drawn with the system's fonts.
- A file setting `family` keeps working as before.
- Whoever upgrades the typeface checks the file against the repository of its tag and updates its checksum, as for Inter.
- How text looks cannot be judged by tests: a person checks it at several scale factors on each platform.
