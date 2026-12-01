# 0047. Run only what was checked

- **Status:** Accepted; in part replaced by [0048](0048-allow-what-is-known-to-be-safe.md)
- **Date:** 2026-12-01

## Context

A review of [ADR 0044](0044-keys-and-arguments-that-go-astray.md) and [ADR 0046](0046-nothing-waits-without-limit.md) showed, with real files, that their protections could be passed by:

- If the program is not there, the library that starts it looks for others with the same name and another extension, and runs the first one: a batch file whose arguments nobody checked. With an empty entry in `PATHEXT` it ends the whole window instead.
- `cmd.exe`, which runs batch files, also reads their path again. With a space in it and an argument in quotes, or with characters such as `&` or `,`, it runs a neighbour of one of its directories.
- Keys that closed a panel were held only in some forms, and those typed as a session ended by itself went to the one shown next.
- A single slow search changed the user's shell for another without saying so.

## Decision

- **Programs are found by Woop alone.** The file must exist; on Windows it must end in `.exe`, `.com`, `.cmd` or `.bat`, without control characters. It is kept open, so that it cannot be removed or replaced, until it was started.
- **Batch files** are refused if their path has `& | < > ^ % ! ( ) , ; = "`, or if it has a space and an argument needs quotes. Parentheses are refused in arguments too. They are never taken for the shell they are named after, so they get neither the integration nor its token.
- **Enter and Escape** that close a panel reach no pane until released, in any form. Whether they are down is followed always, since a release may come together with the press.
- **When the session that has the keys ends by itself**, no key reaches the one shown in its place for half a second.
- **Tabs of a command** are always sent as spaces: output can turn the bracketed paste mode on.
- **A shell in place of the usual one is told**, and not kept. After a search that took too long none is tried for 10 seconds. Directories and programs have threads of their own, and what fails to start is looked for again.

## Consequences

- A batch file in `Program Files (x86)`, or in a folder with a space and with arguments that have spaces, has to be configured with the program it runs. The message says so.
- Programs that are aliases of the system's store cannot be kept open; a moment remains between the check and the start.
- Tabs written in the editor are not kept, not even inside a text of several lines.
- This replaces what 0044 and 0046 say about batch files, held keys, tabs and the cache of programs.
