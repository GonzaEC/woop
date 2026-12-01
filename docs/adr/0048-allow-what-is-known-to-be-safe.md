# 0048. Allow what is known to be safe in a batch file's path

- **Status:** Accepted; in part replaced by [0050](0050-believe-the-paste-mode-only-from-who-set-it.md)
- **Date:** 2026-12-01

## Context

A review of [ADR 0047](0047-run-only-what-was-checked.md) ran real files past it. The characters it refused in the path of a batch file were not all: `@` next to a space, and every Unicode space, also made `cmd.exe` run a neighbour. It also found that the usual shell was looked for even when another one was configured, so that a slow search for the first kept the second from ever starting, and that a batch file named without its extension was still taken for a shell and given the token.

## Decision

- **The path of a batch file is made only of what is known to be read as it is written**: letters and digits of any language, the space, and ``\ / : . - _ + ~ ' [ ] { } # $ ` ``; `@` only without a space. Directories that end in a space or a dot, and command lines that `cmd.exe` could not read whole, are refused too.
- **A program that cannot be kept** from being replaced while it starts is not started, unless it may not be read or is an alias of the store. What another program holds for a moment is tried again for 100 ms.
- **Only extensions that can be started** are looked for, whatever `PATHEXT` says. On Windows a full path without an extension is looked for before deciding whether it is a shell.
- **The usual shell is looked for only if it is needed**, and each search has its own pause after it took too long.
- **After a session ends by itself**, what an input method writes is dropped like any key, and the wait goes on while keys come within 120 ms of each other, for at most 5 seconds: one of them may be held down. The wait is 700 ms, longer than the usual time before a key repeats. Shortcuts of the window work meanwhile.
- **A key pressed twice without a release** is no longer held.

## Alternatives considered

- **Adding the characters that were found** to those refused. Two reviews found more each time.

## Consequences

- Batch files in folders with characters that are not letters or digits, such as `Program Files (x86)`, or with combining marks, have to be configured with the program they run.
- Who goes on typing as their session ends loses what they write for up to 700 ms, or for as long as they type without a pause of 120 ms, at most 5 seconds.
- A key whose first repeat takes longer than the wait reaches the next session.
- This replaces what 0047 says about the paths of batch files, the files that are kept, the pause of searches and the wait after a session ends.
