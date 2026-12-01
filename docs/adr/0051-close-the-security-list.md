# 0051. Close the list of small security items

- **Status:** Accepted; in part replaced by [0056](0056-after-the-final-review.md)
- **Date:** 2026-12-01

## Context

Reviews since milestone 3 left low findings about files, the token of the marks, what output can store or cost, and time. They are closed together before the first release, each with a change or a reason.

## Decision

- **Files that decide what runs or is offered** (the configuration, specifications, what is remembered, the shell's history and the integration scripts) are used on Unix only if they and every directory above them, as written and with links followed, belong to the user or the administrator, and nobody else can write them; so do those that each link on the way leads through. Directories with the sticky bit count as private, except the one a configuration file is in. What cannot be checked is refused. The user is the owner of `/proc/self`, or of the home directory where there is none, since the standard library does not say who runs the program.
- **They are opened without waiting**, and so are the files of repositories and of SSH read for completion: a pipe put in their place is refused. Integration scripts are replaced at once, and links in their place are not followed. A configuration file that is a link to one that does not exist yet is created where the link leads.
- **The prompt of bash names variables** that hold the marks, so that exporting it gives the token to no program; nor are the variables exported, whatever the environment or `set -a` say. zsh, where that needs an option that is off, stops exporting the prompt instead, and takes the marks out of it while a command runs.
- **A session takes no marks** until it is given the token they carry.
- **Between the parser and the emulator** a filter passes everything on, but limits the marks stored over a cell to those that are drawn, the characters one KiB of output writes by repeating one (`CSI b`) to eight screens, tabs to those of a row, and titles, which can be put aside thousands of times, to what is shown. Links of cells, which Woop does not use, are not kept. It sees what the parser understood, so it cannot get out of step with it.
- **bash before 4.4 says in its prompt mark** that it never asks for bracketed paste. At its prompt the mode is not believed, as in PowerShell ([ADR 0050](0050-believe-the-paste-mode-only-from-who-set-it.md)). Whether a shell is at its prompt is known from its marks, not from the editor, which the other screen keeps off.
- **The time no key reaches a pane** after a session ended runs from when what takes its place is drawn.
- **The threads that ask drives** about agents and remembered directories are bounded too ([ADR 0046](0046-nothing-waits-without-limit.md)). With four searches for agents waiting, those known stay.

## Alternatives considered

- **Checking owners and access rights on Windows, and keeping those of a replaced file.** The standard library does neither, and calling the system needs `unsafe` or a dependency for it.
- **Taking the bits of the token from the operating system.** Without a dependency only Unix offers it as a file. The keys of the hash they come from are the system's, and no output of it is known before.
- **Asking whether a drive letter is a network share** when sessions are restored. It needs the same calls, or contacts the share. The user mapped it, and Windows connects to it on its own.
- **Starting shells elsewhere and changing directory**, against libraries planted where they start. Tried on Windows 11 with a library under the name of each of the 3,525 of the system, and of some that programs look for and it does not have: PowerShell, `cmd.exe` and Git Bash, running ordinary commands, loaded none. A control did load it.

## Consequences

- A home or configuration directory its group can write makes Woop ignore the configuration and say so, where it used to look only at the last directory. A cache directory like that leaves the shell without the integration, and a notice says it.
- In a container without privileges, the directories of users it cannot see count as the administrator's, if nobody else can write them: they cannot be told apart from inside.
- Output that repeats characters over more than eight screens within one KiB loses some of them, and what follows in it may be out of place. Going over the repetitions still takes the parser up to 16 ms for each KiB, or 36 with marks.
- What is accepted is listed under "Known limits" in the roadmap.
