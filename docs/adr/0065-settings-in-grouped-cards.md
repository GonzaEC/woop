# 0065. Group the settings in cards

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The settings fill the window ([ADR 0036](0036-settings-write-the-configuration.md)): the names of their sections on the left, as text, and each setting as a loose row on the right. With several sections and many rows, nothing grouped the settings that go together, and the page read as a list rather than as a panel of the system.

For the visual polish of milestone 14, three designs were drawn: grouped cards, one page with a search, and a sheet over the terminal. The user chose grouped cards.

## Decision

- **An icon for each section** in the list on the left. The icons are drawn in Woop's own way, as lines on a square of 16: a shaded square for Appearance, a list for Completions, a keyboard for Shortcuts, and the existing icons for Terminal and Agents.
- **A heading for each section's page**, and its settings **grouped in cards**: a small heading, then a card of the panels' radius with a hairline between its rows.
  - Appearance: the theme gallery; Text (the font and its size); Behaviour (animations, opening the last sessions, desktop notifications).
  - Terminal: Shell.
  - Agents: the agents; Add an agent, with restoring the default ones.
  - Completions: the user's specifications; files that cannot be used; the commands.
  - Shortcuts: one card of every action.
- The fields of a row share its width where they must, so a row never runs past its card.
- Nothing changes in what the settings do or how they are written ([ADR 0036](0036-settings-write-the-configuration.md)).

## Alternatives considered

- **One page with a search.** A setting is found fast, but the page grows long and loses its sections.
- **A sheet over the terminal.** It keeps the session in view, but leaves little room for the longer sections.

## Consequences

- Settings that go together are seen together, and the page reads as one panel.
- A search over the settings can still be added to this layout later.
