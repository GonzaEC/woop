# 0062. Round the window's corners on Windows 11

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

On Windows and Linux, Woop draws its own title bar and edges ([ADR 0035](0035-studio-interface.md)). Windows 11 rounds the corners of ordinary windows, but not of one without the system's frame: Woop's stood out with square corners and no shadow, against the rounder panels and cards of milestone 14 ([ADR 0059](0059-a-typeface-for-the-grid.md)).

Asking the system for rounded corners is a call to the desktop window manager. It was expected to need `unsafe` code of Woop's own, which needs an ADR. It does not: the window library already offers the setting.

## Decision

- On Windows, the window asks for **rounded corners** (`CornerPreference::Round`, the system's own radius) and **the system's shadow** (`undecorated_shadow`), both window settings of iced. Windows 11 draws them; earlier versions keep square corners. A maximized window has square corners, as the system decides.
- No `unsafe` code and no new dependency: the call is made by the window library Woop already uses.
- Linux and macOS are unchanged: macOS keeps its native frame, and on Linux the compositor decides.

## Alternatives considered

- **Calling the window manager directly**, with the window's handle. It needs `unsafe` code and a binding to the system's libraries, for the same result.
- **Small corners** (`RoundSmall`). They match the window's panels less well than the system's usual radius.
- **No shadow.** Without it, a window with no frame does not stand out from what is behind it.

## Consequences

- The window looks like the other windows of Windows 11.
- The shadow may show as a thin line along the top on some systems; this is checked by hand.
