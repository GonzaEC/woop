# 0060. List agents first in the sidebar, with filters and a search

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

The sidebar listed every session grouped by project, agents and terminals alike, with a second line saying what each one did ([ADR 0030](0030-sessions-sidebar.md), [ADR 0035](0035-studio-interface.md)). With several agents at work, the one that needed the user could be anywhere in the list, and there was no way to find a session but to read them all.

For the visual polish of milestone 14, three layouts were drawn: a compact list, a list with each session's activity, and agents first. The user chose agents first.

## Decision

- **Agents first, on cards.** Under "Agents", each agent is a card:
  - its name, a tag with its state ("Needs you", "Working", "Waiting") and how long it has run;
  - below, its project and its last notice, quoted, since they are the program's words.
  
  The agents that need the user come first, then the others in the order of their tabs. The card of one that needs the user has an edge of the warning colour, and the shown one an edge of the accent.
- **Terminals after them, one line each**, under "Terminals": a dot with what it is doing (running, failed), its icon and its name. "Move up" and "Move down" move a session within its own list.
- **Filters**: All, Waiting (agents that wait for the user) and Working (agents that work, terminals that run a command), each with how many sessions it holds.
- **A search** over the name, the project, the last command and the agent's notice: every word typed must be in one of them, in any case. It opens with a click on it, from the palette, or with Ctrl+Shift+K (Cmd+Shift+K), a new action `search-sessions`. While it is open it takes every key, as renaming does: typing never reaches a shell. Enter shows the first session listed, Escape ends the search, and a click on a session shows it. The sidebar stays usable meanwhile; a click elsewhere ends the search. What is typed is bounded and without control characters, as a session's name is.
- **New terminal and New agent** move to the top of the sidebar, above the search.

## Alternatives considered

- **A compact list**, one line per session. It fits the most sessions but says least about what each is doing.
- **Every session with its activity, by project.** Close to the earlier sidebar; an agent that needs the user is still found by reading the list.

## Consequences

- The agents that need the user are always at the top, whatever their tab.
- Sessions are no longer grouped by project; the project is shown on each agent's card.
- The search adds one more mode that takes the keyboard. It is checked by the tests of keys that close a panel, as the others are.
- Archived sessions, shown at the bottom of the sidebar in the designs, come in a change of their own.
