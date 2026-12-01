# 0054. Share the time and the memory

- **Status:** Accepted; in part replaced by [0056](0056-after-the-final-review.md)
- **Date:** 2026-12-01

## Context

Each session was cheap, and nothing looked at all of them together: each kept 10,000 lines, and each that printed took its time of every round. Other low findings about cost were open too, and no benchmark was kept to tell whether a change made something worse.

## Decision

- **The history is shared.** Panes keep 10,000 lines each while that is at most 12 million cells together, six full ones of 200 columns. Beyond that all of them keep fewer, never less than 1,000, and what is more than that is forgotten at once.
- **The time of output is shared.** The pane with the focus has its 4 ms. Those without it that printed in the last 100 ms share 4 ms more, and one that is not shown takes at most 1.
- **A snapshot uses the memory of the one before.** A large one came straight from the system each time, which fills it page by page: that is why 100x300 cost five times what 50x200 did.
- **Marks are not given to the emulator**, which only writes them down, letter by letter, for a message nobody reads. It is given an empty sequence in their place, which ends what came before and leaves its parser in the same state. Those that are cut between two reads are given whole.
- **Sessions are opened again one at a time**, the one that was shown first. Until all are open nothing is remembered, so closing the window loses none.
- **What is remembered is written on a thread of its own**, the last state only. Closing the window waits for it, for a second at most.
- **The user's specifications** are read up to 4 MiB in all.
- **`crates/woop-term/examples/measure.rs`** measures the core, and the audit runs it.

## Alternatives considered

- **A setting for the length of the history.** It would still be multiplied by the number of panes.
- **Dropping the history of hidden panes first.** Which session is shown is no measure of which history matters.
- **Keeping the places of folds between snapshots, and finding the last used row while copying.** With 2,000 collapsed blocks a snapshot takes 129 µs instead of 84; it is not worth a cache that has to be kept right.
- **Drawing the editor's caret without redrawing the window**, and building only the sessions of the sidebar that changed. The first is two frames each second, only while the window has the focus; the second needs a feature of the interface library that brings a dependency. Accepted as they are.

## Consequences

- Measured, release: 24 panes of 200 columns with a full history take 395 MB instead of 1,356. A snapshot at 100x300 takes 250 µs instead of 410. Output full of marks goes at 79 MB/s instead of 33. Plain output is 1 to 2% slower, which is the noise of the measure or little more.
- Opening the seventh pane of 200 columns shortens the history of the others, and closing it does not bring that back.
- A pane in the background that floods slows the others of the background, not the one in use.
