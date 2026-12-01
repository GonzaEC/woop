# 0050. Believe the paste mode only from who set it

- **Status:** Accepted
- **Date:** 2026-12-01

## Context

Reviews of [ADR 0048](0048-allow-what-is-known-to-be-safe.md) and [ADR 0049](0049-ask-before-a-paste-that-runs.md) tried them with real shells and files.

- The question knew that a mode forged at the prompt of PowerShell counts for nothing, but what was sent did not. PowerShell takes the line feeds of such a paste as lines inserted above, and ran them **backwards**: `cd build` and `Remove-Item *` deleted first. The editor sent commands of several lines the same way, without a question, and had done so since it exists.
- The mode stayed on for the next command, so nothing was asked in a program that does not know it. `cmd.exe` has no marks and never sets it, and was believed too.
- Windows gives programs that read the console in an older code page control characters in place of some signs: a carriage return for a musical note, Escape for an arrow.
- The question showed a tab as spaces, but a tab is a key, which completes what comes before it. Spaces could push text out of view. Its button ignored the time to read it, which began before it was drawn, and in a small window the buttons had no room.
- A program whose deletion is pending is refused by Windows with the same error as one that may not be read, which starts. It could then be replaced by a batch file beside it, with arguments nobody had checked.

## Decision

- **One mode for what is asked and what is sent**, also for the editor's commands: at the prompt of PowerShell, without bracketed paste.
- **The mode is forgotten when a command starts** (its signed mark). Shells that use it turn it off before that, so only what the command itself asks for counts.
- **A session of `cmd.exe` always asks.** What is sent follows the mode, since a program may run inside it.
- **On Windows, signs that a code page turns into control characters** are asked about like line breaks, unless the mode is on. The bullet, the section and the paragraph signs are left out, as they are common and do little.
- **The question names what could mislead**: tabs, and more than eight spaces in a row. It says when there may be more to scroll to, and its buttons keep their room.
- **The time to read it starts when it is first drawn**, holds for its button, and starts over when the window gains the focus. What is too large to be sent is refused instead.
- **A program that may not be read is opened with the right to run it**, which keeps it like any other and which one that is being deleted does not grant. Nothing else is started without being kept, but the aliases of the store.
- **While a session that ended is waited for**, clicks that act and requests to close are dropped too, a key whose press is handled late is held, and a window shortcut counts only from the pane that has the focus.

## Alternatives considered

- **Sending carriage returns inside a bracketed paste.** Keeps the order in PowerShell, but runs each line in programs that do not know the mode.
- **Pasting tabs as spaces.** Would spoil files written through a paste.

## Consequences

- Output of the command that runs (a remote machine, a program inside `cmd.exe`) can still turn the mode on for itself. A shell that never sets it, such as bash 3.2, is believed at its prompt, where the editor covers most of it.
- What is kept is the file that was reached, not its name: a link in its path may be changed, and `cmd.exe` opens a batch file after it was released. Who can do that can change the program itself.
- This replaces what 0048 says about programs that may not be read, and what 0049 says about PowerShell, what is shown and when Enter counts.
