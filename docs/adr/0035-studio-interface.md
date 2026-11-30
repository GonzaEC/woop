# 0035. Give the interface its own type, icons and frame

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

The interface was drawn with the terminal's font at one size, without icons, in the system's frame. Nothing stood out from anything else, and each part had its own spacing. [ADR 0027](0027-one-visual-language-for-the-window.md) and [ADR 0030](0030-sessions-sidebar.md) set colours and structure, but not a typographic scale or a set of components.

## Decision

We will follow the "studio" design, chosen by the user among three drawn directions.

- **One module for the look** (`ui`): a proportional typeface, two sizes, two weights, the surfaces derived from the theme, and the few widgets everything is made of. The grid and the command text keep the terminal's font.
- **Icons are drawn** as lines by Woop, so no image or font has to be loaded for them.
- **The window draws its own title bar** on Windows and Linux, with the sidebar's button, the way into the command palette and the window's buttons; its edges resize it. macOS keeps its native one.
- **The terminal is a panel** set into a darker window. Sessions are grouped by project in the sidebar.
- **Colour means something.** The default dark theme is a neutral graphite, replacing that of [ADR 0028](0028-default-theme-deep-ink-with-a-teal-accent.md). Only what failed, waits for the user, or takes the keyboard has a colour.
- **Blocks** are separated by a hairline and say their result in the interface's type; a failed one has a faint wash. Their margin keeps its gestures. **The command editor** is a card with the directory under it.

## Alternatives considered

- **A dense cockpit** with a third column for the agent, and **a light document** with the sessions on top: drawn, and not chosen.
- **Keeping the system's frame.** Simpler, but it cannot hold the window's tools.

## Consequences

- Moving, resizing and maximizing the window are now Woop's to get right on Windows and Linux. System gestures tied to the native title bar, such as the layouts shown over the maximize button, are lost.
- Inter is bundled (`crates/woop-app/fonts`), which adds about 860 KB to the program. Its variable file is listed twice, as regular and as semibold, since the text engine finds only one weight in it.
- Themes keep their settings; colours set by the user still apply.
- Choosing a folder uses `rfd` (MIT, maintained, widely used, no network access). Its Linux part can run a program found by its name in `PATH`, so it is used on Windows and macOS only; elsewhere the click writes `cd` in the editor. It raises the minimum Rust version to 1.92.
