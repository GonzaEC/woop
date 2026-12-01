# 0039. Remember the sessions

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

Each start of Woop was an empty window: sessions, their names, directories and splits had to be made again every day.

## Decision

- **What is remembered:** the terminals with their names, directories and splits, which one was shown, and the window's and the sidebar's size. Never commands, output or history, which can hold secrets.
- **Agents are not started again.** Starting a program, above all one that can act and cost money, is for the user to ask for.
- **A file of its own,** apart from the configuration: `%LOCALAPPDATA%\woop\state.toml`, or `$XDG_STATE_HOME/woop/state.toml` (`~/.local/state` by default). It is written as the configuration is ([ADR 0036](0036-settings-write-the-configuration.md)): private to the user and replaced in one step.
- **Read as if it were hostile:** bounded in size, sessions and panes; anything broken means starting empty. On Windows only directories of local drives, reached through no link, are opened, and looking at them has a time limit. Directories on network shares are neither kept nor opened, since opening one offers the user's credentials to that host. A directory that is gone means the default one.
- **When:** as sessions and panes open and close, and as the window closes. Not on a timer.
- `interface.restore`, also in the settings, turns it off.

## Alternatives considered

- **Keeping the output too.** It can hold secrets, and the shell that printed it is gone.
- **Keeping the shells alive in the background.** Processes that outlive the window are a much larger change.

## Consequences

- A directory is known only where the shell integration reports it; elsewhere the default one opens.
- With two windows, the last to close decides what is remembered.
- After a crash, names and sizes changed since the last session was opened or closed are lost.
