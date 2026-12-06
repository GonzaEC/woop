# 0067. One shape for every card, a steady cursor and a first welcome

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The last part of the visual polish of milestone 14 was a set of details:

- **Corners.** The interface had six radii: 12, 8, 6, 5, 4 and 3 pixels were mixed between panels, menus, tags, buttons and the actions of a block.
- **The cursor.** The cursor of the grid was drawn with the shape the program asked for, the same in a pane that takes the keys and in one that does not, and while the window has no focus.
- **The first start.** A first start showed the same thing as any empty terminal: a short list of shortcuts ([ADR 0035](0035-studio-interface.md)).

Three designs of each were drawn; the user chose the first of the corners, the second of the cursor and the first of the welcome.

## Decision

- **Two radii.** 12 pixels for surfaces: panels, cards, menus, the palette, the search bar and whatever floats over the window. 8 pixels for what sits in a surface or in the flow: rows, buttons, fields, chips, tags, the strip with the command and the actions of a block. Something drawn inside a control follows it, its radius less the gap between them. Only marks smaller than a line of text (keycaps, dots, the scroller) and the miniatures of themes keep their own.
- **A steady cursor that says where typing goes.** It does not blink. A block cursor is drawn as its outline when its pane does not take the keys (another pane, an open menu or panel) or the window has no focus. A beam or a line that a program asked for stays as it is.
- **A welcome on the first start.** A card over the window greets the user, offers the built-in themes as small squares, names the shortcut of the palette, and closes with Start, Enter, Escape or a click outside it. A theme picked there is written to the configuration as the settings write it, and the window follows it at once. While the card is shown it takes every key, so nothing typed reaches a shell unseen. That it was seen is remembered in `state.toml` as `welcomed = true`; it is shown again only if that file is lost. The list of shortcuts in an empty terminal stays.

## Alternatives considered

- **Firmer corners (10 and 6) or round buttons and chips.** Not chosen; 12 and 8 were already the most used.
- **A blinking cursor.** It draws the screen again twice a second while nothing happens, against the rule of doing no work while the shell is idle.
- **A guided tour of several steps.** More than a first start needs; the palette and the settings are where the rest is found.

## Consequences

- One rule decides every corner: a new surface takes 12, a new control 8.
- Changing which pane takes the keys, or the focus of the window, draws the grid again, as a change of focus already did.
- Woop writes `state.toml` once more, when the welcome closes.
