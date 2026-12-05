# 0063. Mark each block with an edge of its status

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

Each command block was set apart by a hairline above its prompt ([ADR 0035](0035-studio-interface.md)). How the command ended showed only in a small label at the end of the prompt's row, and as a tint on the prompt's row of a failed one. A long output pushed both out of view, so which commands had failed could not be seen at a glance.

For the visual polish of milestone 14, three designs were drawn: an edge of the block's status, each block on a card, and a timeline. The user chose the edge.

## Decision

- **An edge along each block**: a bar 2 pixels wide in the padding left of the grid, from the block's prompt to the row before the next one, with a small gap between blocks. Its colour says how the command ended:
  - the accent while it runs;
  - the theme's success colour for exit code 0;
  - the failure colour for any other;
  - a neutral line when the shell did not report one.

  A block whose command is still being typed has none. The edge is drawn for the rows of a block that are in view, also when its prompt is above them.
- **A failed block is washed lightly** over all its rows, from its edge on, instead of only its prompt's row.
- **The hairline above each prompt is gone**: the edges and the gap between them set the blocks apart.
- The label at the end of the prompt's row is unchanged: the exit code of a failed command and how long it ran.

## Alternatives considered

- **Cards**, each block in a rounded card with a header. They take room from the output, and many short commands become a stack of frames.
- **A timeline**, a dot for each command joined by a line. It moves the whole output to the right.

## Consequences

- The status of every block in view is seen at a glance, however long its output.
- The drawing costs one rectangle per block in view, and one more for a failed one: nothing is added per cell or per byte.
- The theme's success colour, until now only in the configuration, is used in drawing.
