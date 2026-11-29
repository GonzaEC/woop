# 0031. Run command-line agents in sessions of their own

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

Woop is meant for daily work with command-line agents, programs that edit code and run commands from a conversation in the terminal (roadmap milestone 8). Until now, an agent was started by typing its name in a shell, and its session looked like any other. The sessions sidebar ([ADR 0030](0030-sessions-sidebar.md)) has a place for agents, as cards above the terminals, and needs to know which sessions run one.

## Decision

- **Presets.** An agent is a name, a program and its arguments, listed in the configuration's `[[agents]]`. Without a list, Woop offers Claude Code (`claude`), Codex (`codex`) and Gemini (`gemini`). A list replaces these. At most 32 agents are kept, checked like the shell: printable text, bounded arguments.
- **Only installed agents are offered.** When the window starts and when the configuration is reloaded, a background thread looks each program up as starting it would (`woop_pty::find_program`). The sidebar's `+ Agent` lists those found. A search that finishes after a newer one is dropped.
- **Agent sessions.** Choosing an agent opens a new session running its program directly, in the focused session's directory and at its size:
  - Agents start through `shell_integration::spawn_agent`. It never adds the integration or passes the token, even when an agent's program is a shell, yet its session requires a token ([ADR 0018](0018-per-session-mark-token.md)), so an agent's output cannot create blocks.
  - On Windows, agent sessions run with `NoDefaultCurrentDirectoryInExePath=1`. Agents installed by package managers are often `.cmd` shims that run a bare `node`, and `cmd.exe` would otherwise look for it in the current directory first. A repository the user opens an agent in could plant one there. The variable is inherited, so it also covers the commands the agent runs through `cmd.exe`.
  - An agent that cannot start is reported in a notice, and no shell is opened in its place.
  - The session closes when the agent exits, as a shell's does.
- **Cards.** Agent sessions are drawn as cards at the top of the sidebar, under "Agents". Each card shows the agent's name, a badge, and the directory it started in with how long it has run. The badge will show the agent's state once that is followed from its output (the next step of milestone 8).
- **Program lookup on Windows.** A name without an extension is looked up only with the extensions of `PATHEXT`, as Windows itself does. Package managers install an extensionless shell script next to a `.cmd` (npm's `gemini` and `gemini.cmd`), and the script was found first, then could not be run.

## Alternatives considered

- **Typing the agent's name into a new shell.** The agent would then run inside the user's shell, but Woop would type text the user did not, which the security rules forbid. The session would also end in a shell after the agent exits.
- **Offering every preset whether installed or not.** It avoids the search, but it lists agents that only fail when chosen.

## Consequences

- An agent is one click from the sidebar, in the directory the user works in, and its session is marked as an agent's.
- Agents are not started through the user's shell, so its profile does not run first. Configuration that agents read from the environment comes from Woop's own environment.
- Looking programs up touches the file system, so it runs off the interface thread, once per start and reload.
