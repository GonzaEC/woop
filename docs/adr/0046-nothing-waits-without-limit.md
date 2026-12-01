# 0046. The window waits for nothing without a limit

- **Status:** Accepted; in part replaced by [0047](0047-run-only-what-was-checked.md)
- **Date:** 2026-12-01

## Context

Opening a session asked the file system, on the interface thread, whether the directory of the focused pane was there, and where in `PATH` the shell or the agent was. A network drive that does not answer blocks such a question for a long time, and the window with it. The directory comes from a mark, so in a shell without the token a program could choose it.

Two more things depended on others: a hidden session that floods took as much of each frame as the shown one, and a click in the sidebar named a place in the list, which another session could have by then.

## Decision

- **Questions to the file system that a session waits for have a limit**: 500 ms for a directory, 1 second for a program. They run on threads of their own, of which at most 16 may be stuck; with all of them stuck the answer is "no" at once.
- **Programs are looked for once**, until the configuration is read again or one fails to start. Agents are started from the path where they were found, and not looked for again.
- **There is always a shell.** If the usual one is not found in time, the system's own is started by its full path.
- **A hidden session** applies output for 1 ms in each turn instead of 4.
- **A click in the sidebar names the session.** If it ended, nothing is shown in its place.

## Alternatives considered

- **Starting sessions without waiting.** The window would never wait at all, but a pane would exist before its session, with every use of it in doubt. The limits take away most of the harm for little.
- **Asking only local drives.** A mapped network drive looks like a local one.

## Consequences

- With a dead drive, opening a session can still hold the window for up to 500 ms, and up to 1 second the first time a program is looked for.
- A slow but working drive may be taken for a dead one; the session then starts in the default directory.
- A program installed elsewhere is noticed when the configuration is read again, or when the known one does not start.
- Starting the process itself has no limit: the system may look at its directory once more.
