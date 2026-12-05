# 0061. Archive sessions, keeping only what they were

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

A session that is not needed now, but will be later, could only be left open or closed. Left open, it fills the sidebar; closed, its name, its directory and the agent it ran have to be found again. The designs of the sidebar for milestone 14 ([ADR 0060](0060-agents-first-in-the-sidebar.md)) keep such sessions at its bottom, archived.

Woop already remembers the open sessions between runs in a private state file ([ADR 0039](0039-remember-sessions.md)). It keeps what a session was, never what it ran or printed.

## Decision

- **Archive** is a new item of a session's menu, before Close. It closes the session as Close does, asking first in the same way if something runs, and keeps:
  - its name: the one the user gave it, or the one Woop showed;
  - its directory: the shell's, from the signed marks ([ADR 0022](0022-working-directory-from-signed-marks.md)), or the one an agent started in;
  - the name of the agent it ran, if any;
  - when it was archived.

  Nothing else: no command, no output, no history, no arguments of the agent.
- **Kept in the state file**, with the open sessions, and whether or not the open ones are remembered: archiving is the user's explicit choice. The latest come first, and at most 32 are kept. Names are read back as session names are: bounded, without control characters or changes of direction, and drawn as text only. A directory is kept only if it is one the file may hold (local and absolute).
- **At the bottom of the sidebar**, "Archived (n)" opens and closes their list. Each row shows the name, the agent or the folder, and how many days ago it was archived. A click opens the session again and removes it from the list; a button forgets it.
- **Opening one again** starts a new session in its directory, if that is still there (checked off the window's thread and for a limited time, as for the remembered ones), and otherwise in the default one. An agent is looked up by name among the installed ones ([ADR 0031](0031-agent-sessions.md)); one that is not installed is reported and stays archived. Nothing runs but the shell or the agent's own command: what the session ran before is never run again.

## Alternatives considered

- **Keeping the session running, hidden.** Programs would go on running, and using memory, out of sight.
- **Keeping its output.** The state file would hold what programs printed, which may include secrets, and would grow with it.

## Consequences

- Archived sessions survive restarts, in the same private file as the open ones.
- An agent is opened again as a new conversation: what it remembers of earlier ones is its own concern.
- A name the user did not give is chosen again when the session opens, as for a new one.
