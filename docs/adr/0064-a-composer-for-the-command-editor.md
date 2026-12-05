# 0064. Polish the command editor into a composer

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The command editor is a card under the grid ([ADR 0016](0016-command-editor-at-the-prompt.md), [ADR 0035](0035-studio-interface.md)). It showed the text, then the directory, the git branch, a message if any, and the button that runs the command. Whether the keyboard was in it showed only as a slightly brighter line around it. How the last command ended was only on its block, which a long output pushes out of view.

For the visual polish of milestone 14, three designs were drawn: a polished composer, a minimal line, and a card with a toolbar of where the command runs. The user chose the composer.

## Decision

- **Rounder**: the card takes the radius of panels (12 pixels).
- **The accent shows where the keyboard is**: while the editor takes the keys, the line around the card is of the accent, and so is a prompt's mark (`❯`) before the text. Otherwise both are muted. The mark takes two cells of room, which the editor's wrapping, its grey suggestion and the completion list all count.
- **How the last command ended**, in the footer after the directory and the branch: a dot and its duration, of the success colour for exit code 0, or its exit code and duration, of the failure colour, for any other. It is read from the pane's blocks, so only a shell with the integration, which reports it, shows one ([ADR 0011](0011-shell-integration-and-command-blocks.md)).
- **What the keys do now**, where there is no message: "→ accepts" while a suggestion is shown, "Shift+Enter: new line" otherwise. Messages, such as asking to press Enter again, come first.

## Alternatives considered

- **A minimal line**, without a card. It leaves the most room for output, but the editor stands apart from it less.
- **A card with a toolbar** of the shell, the whole path and the branch with its changes. It takes one more row, and counting the changes would mean reading the repository, which Woop does not do.

## Consequences

- The editor shows at a glance whether it has the keyboard, and how the last command ended.
- The text starts two cells further right.
- Nothing new is read: the result comes from the blocks the pane already keeps.
