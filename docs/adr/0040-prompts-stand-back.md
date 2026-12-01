# 0040. Let prompts stand back

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

The same path was on every prompt, on the waiting prompt and in the command editor, as bright as the commands, which did not stand out. Shapes drawn over the grid in the same canvas ended under its text.

## Decision

- **Prompts of submitted commands are dimmed**, up to where the command starts, which the shell integration marks.
- **The waiting prompt is not drawn** while the editor takes its command, the shell's line is empty, nothing is shown after it and nothing is searched: the editor shows the directory and the branch. It is drawn in every other case. Only the drawing changes; the screen and what is copied do not.
- **What lies over the grid is a layer of its own**: the actions of a block and the strip with its command. Within one canvas, text is always drawn over shapes.
- **The line between blocks** goes in the blank row above the prompt, if there is one.
- **The sidebar** shows the last command of each terminal, and marks a failed one only in the sessions not shown.

## Consequences

- A prompt with information of its own is seen only once its command runs.
- Commands shown in the sidebar are quoted, cleaned, cut and drawn within the shaping budget ([ADR 0034](0034-bound-the-shaping-of-symbols.md)).
