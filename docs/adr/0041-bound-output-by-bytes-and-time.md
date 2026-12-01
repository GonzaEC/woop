# 0041. Bound waiting output by bytes, and pumps also by time

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

[ADR 0013](0013-bound-the-cost-of-program-output.md) bounded the output waiting to be applied to 32 reads, meaning up to 1 MiB. Windows delivers about 100 bytes per read, so there the queue was full with 3 KB: the process waited for the next frame, and printing 19 MB took 19.9 seconds instead of the 12 that Windows needs.

The same ADR bounded a pump by bytes only. How long output takes to apply depends on what it is: 128 KiB of line feeds take about 130 ms, during which the window does not draw. The short queue hid this on Windows.

## Decision

- **The queue is bounded in bytes**: 256 KiB, two pumps, in one buffer, so no read costs memory of its own. The buffer never reserves more than the limit, and gives its memory back once emptied. It is a deque behind a mutex, held only while bytes are copied.
- **A pump is also bounded in time**: 4 ms, looked at between pieces of 1 KiB. At least one piece is always applied. What is left triggers another notification, as before. The 128 KiB limit remains.

## Alternatives considered

- **More reads in the queue.** With reads of 32 KiB its memory would be 32 times what is needed; with small reads, each would still cost an allocation.
- **Joining reads before queueing them.** Needs to wait for more output, which delays an echo.
- **Only bytes, but fewer.** A limit that keeps line feeds fast makes ordinary output slow.

ADR 0013 preferred bytes alone because they are deterministic and testable. Both limits are kept, and the function that stops is tested with a clock of its own.

## Consequences

- Printing 19 MB on Windows, taken once per frame, goes from 19.9 to 11.6 seconds. A pump of line feeds goes from about 130 ms to 5 ms.
- A pump takes 4 ms plus one piece, and a piece of the costliest sequences takes longer than that: repeating a character 65,535 times at once, about 65 ms by proportion of what was measured. It took seconds before.
- The time is for each session: many that flood at once add up.
- On Windows, up to 256 KiB already printed are still drawn after a program is interrupted, where it was 3 KB. The interruption itself does not wait for them.
- Less output waits than before (256 KiB instead of up to 1 MiB).
- How much a pump applies depends on the machine's speed; nothing may rely on one pump applying all that waits.
