# 0033. Work out what an agent is doing from its output

- **Status:** Accepted
- **Date:** 2026-11-29

## Context

Agent sessions ([ADR 0031](0031-agent-sessions.md)) are useful side by side only if it is clear which one works and which one waits for the user. Agents do not report this in a common way. Some ring the bell or send a desktop notice (OSC 9, OSC 777) when they need the user, but some do so only in terminals they recognise by name, and send nothing anywhere else. Signals from the program can therefore refine the state but cannot be its basis.

Everything an agent prints is untrusted: it shows file contents and web pages, any of which can hold these sequences.

## Decision

- **Activity is the basis.** An agent that printed something in the last 2 seconds is working; a quiet one is waiting. Output within 400 ms of the user typing, or of the session changing size, is an echo or a redraw and does not count.
- **The bell and notices refine it.** Either one means waiting at once. Output within 1.5 seconds of it is the agent's last redraw; output after that means it went on by itself.
- **Notices.** The mark scanner reads `OSC 9 ; <text>` and `OSC 777 ; notify ; <title> ; <body>`. `OSC 9` followed by a number is another command (progress, directory) and is ignored. Only the last notice is kept, at most 512 bytes, so a flood of them costs no memory. Its text loses control, bidirectional and invisible characters, and is shown on the agent's card until the user types in that session.
- **Bounded.** A card shows at most 64 characters of a notice, in quotes, and a new notice replaces it at most twice per second.
- **Only shown.** The state and the notice are hints. Nothing is run, answered, focused or sent because of them. Only agent sessions follow them; in other sessions notices are discarded.
- **No work while idle.** A timer looks again every half second only while some agent is working.
- The rules are in `activity::Activity`, which is given the time, so each one is tested without waiting.

## Alternatives considered

- **Announcing another terminal's name** (`TERM_PROGRAM`), so that agents send their notices. It would misrepresent Woop, and agents would also use that terminal's other features, which Woop may not have.
- **Reading the agent's screen for known phrases.** Precise until the agent changes its wording or language, and easy to fool with a file that contains the phrase.
- **Changing the agents' own settings** to ring the bell. Woop should not edit another program's configuration; users can do it themselves.

## Consequences

- Every agent has a state, with no configuration.
- The state is approximate. An agent that thinks for over 2 seconds without drawing shows as waiting; one that animates while it waits shows as working. Any output can forge a notice or keep an agent looking busy, which misleads but does nothing else.
