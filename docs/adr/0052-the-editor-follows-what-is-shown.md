# 0052. The editor follows what is shown

- **Status:** Accepted
- **Date:** 2026-12-01

## Context

Low findings about the command editor, its completions and the settings, closed together before the first release.

## Decision

- **In the completion list Tab moves down, Shift+Tab up, and Enter inserts.** Before, Tab inserted and Shift+Tab moved up. A single completion, or a shared beginning, is still inserted by the first Tab.
- **The editor counts the rows that are shown.** The panel grows with a wrapped line, and Up and Down leave it only from its first and last rows. The widget does not say where it wraps, so the text engine is asked as the widget asks it; a first attempt at working it out apart differed in one case of five.
- **Output that switches to the other screen does not take the keys** from an editor that holds text, while the shell's marks say that nothing runs. The panel stays in view, and running the command asks for a second Enter, as whenever the prompt changed. Cleared, the editor gives the keys.
- **Alt with a letter types nothing**, except on macOS.
- **Completions and colours read the command that is written**: after variables given to it, after `sudo`, `doas`, `env`, `nice`, `time`, `nohup`, `command` and `exec` with their options, after a `+toolchain`, inside `--option=value`, after an option that is not known (whose value may follow), and on the lines that continue it. Wide characters take two cells in the list.
- **Shortcuts of the configuration that never run** are told in a notice: those that a fixed key takes first, and Option with a character on macOS.
- **In the settings**, fields that are not being changed follow the file, the buttons of the font's size stop at its limits, and two quotes inside quotes are one, so that any argument can be written back.
- **bash 5.1 and later**: with an array in `PROMPT_COMMAND` the prompt is marked after its last element.

## Alternatives considered

- **Keeping Tab as it was.** Moving in one direction with the key that accepts in the other has no reason to be learnt.
- **Reporting those shortcuts as mistakes of the file**, which would stop all of it from being used.

## Consequences

- Who was used to Tab inserting has to press Enter.
- Asking the text engine takes about 0.08 ms for a line of 200 characters that wraps, and 1.7 ms for one of 4,000, on each key. A line that surely fits is not laid out.
- A program that runs commands and is not in the list hides the arguments of those commands, as before.
- This replaces what [0025](0025-completion-refinements-from-the-milestone-6-audit.md) says about Tab in the list.
