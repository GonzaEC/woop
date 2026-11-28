# 0027. Use one visual language for tabs, blocks, panels and notices

- **Status:** Accepted
- **Date:** 2026-11-27

## Context

Woop's interface grew one feature at a time, and each part had its own look:
- tabs were flat buttons, with the shown tab in the selection colour;
- a block's result was plain coloured text at the end of its prompt row;
- the completion list was a bordered box with columns that did not line up;
- the command palette was a box drawn in the background colour over an undimmed window;
- notices were lines of red text above the panes, whatever they said.

The interface design milestone gives them a common look. The command editor's place came first ([ADR 0026](0026-output-above-the-command-editor.md)), and this decision covers the rest. A drawn proposal was accepted as a whole.

## Decision

- **Surfaces.** Everything drawn over or around the terminal sits on one raised surface, a step from the background towards the text (`theme::raised`): the tab strip, the command editor, the completion list, the command palette and notices. Cards (the completion list and the palette) have a hairline border in the separator colour and rounded corners.
- **A marked choice.** The chosen entry of a list (completion or palette) has the selection colour and an accent edge on its left. Hovered entries take the selection colour too.
- **Tabs.** The tabs sit on the raised strip. The shown tab takes the background colour, so it merges with the panes below it, under a thin line in the accent colour. Other tabs are dimmed, and lighten when hovered. A `+` at the end opens a new tab.
- **Block results.** A block's result is a chip: its colour over a faint wash of the same colour (`theme::tint`), with `✓` and the time for a success, `✗`, the exit code and the time for a failure, and `●` while running. As before, it is drawn only where the prompt row is blank.
- **Completion list.** A card floating just above the editor, lined up with its text. It has columns for the kind, the label (as wide as the widest label shown, up to 40 cells) and the description. A last row shows the position in the list and the keys: `↑↓` choose, Tab insert, Esc close.
- **Command palette.** A centred card near the top over the dimmed window. It has an input row with the editor's marker, the matching commands below it, and each shortcut drawn as keycaps, one per key.
- **Notices.** A slim banner under the tabs for each notice, on the raised surface, marked by a bar and text in the warning colour: the theme's yellow, `ansi[3]`, so that themes and the user's colours set it too.

## Alternatives considered

- **Separate colours for each surface in the configuration.** These would give finer control, but they would add settings for what can be derived. Deriving the surfaces from the background and text keeps every theme, and the user's own colours, consistent.
- **Red for every notice.** It is what was there, but most notices are not errors (a close request, a configuration kept). A failed command keeps the failure colour.

## Consequences

- One surface colour, one accent and the existing selection and separator colours cover every panel. A theme changes them all at once.
- The completion list's label column follows the widest label in view. Moving through a long list can therefore shift where the descriptions start.
- Chips take two more cells than the old labels, so they are left out on slightly narrower prompt rows.
