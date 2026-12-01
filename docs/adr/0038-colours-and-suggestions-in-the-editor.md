# 0038. Colour the command and suggest the rest of it

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

The command editor showed plain text, and recalling a command meant walking the history or opening the completion list.

## Decision

- **Colours** tell apart the command, its known subcommands, options, quoted text, variables, operators and comments. They come from the theme's 16 colours. Only what is written and the specifications decide them: no file is read and no program is looked for.
- **A suggestion** follows the line in grey: the rest of the newest command of the history that starts like it, or of the only word the specification offers. Right takes it all, Ctrl+Right (Option+Right on macOS) one word. It is only text in the editor: it runs when the user runs it.
- **Never several lines**, nor text with control or hidden characters: the history may come from a file, and what is taken must be what was shown.
- **Bounded:** lines up to 4 KiB, 20,000 commands of the history, 300 characters. The line is looked up once per change.

## Alternatives considered

- **Marking commands that do not exist.** It needs to look in `PATH` on each key, where a slow or unreachable directory would hold typing back.
- **Suggesting files.** The completion list already offers them, with Tab.

## Consequences

- The colours come from a scanner of their own, simpler than the shell's grammar: unusual syntax may be coloured wrong, which changes nothing else.
- Right at the end of the line no longer does nothing while there is a suggestion.
- A suggestion is offered only if it fits on the line whole, with characters of one cell, so what is taken is what was shown.
