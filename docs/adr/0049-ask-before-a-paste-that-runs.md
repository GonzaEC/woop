# 0049. Ask before a paste that runs

- **Status:** Accepted; in part replaced by [0050](0050-believe-the-paste-mode-only-from-who-set-it.md)
- **Date:** 2026-12-01

## Context

A program that has not asked for bracketed paste cannot tell pasted text from keys: each line break reaches it as Enter. Text copied from a web page, which can hold more than what was seen when it was selected, then runs as soon as it is pasted. Woop's editor is not affected, since it holds the text until Enter, but every other place is: a program that reads lines, a shell without the integration, or the shell's own line.

## Decision

- **Pasting text with a line break asks first**, unless the program asked for bracketed paste. A single line that ends in a line break asks too: it runs as well. This covers the keyboard, the right click, the palette, input methods, and text too long for the editor, which goes to the shell's line.
- **At the prompt of PowerShell** it asks whatever the mode says: that shell does not ask for bracketed paste, so something it printed did.
- **The question shows what would be sent**, after control characters are removed, with its lines numbered and wrapped so that nothing is past the edge. Characters other than ASCII and accented Latin letters are shown by their number, as they may be invisible or look like others. At most 200 lines and 8,000 characters are shown, and it says when there is more.
- **Enter pastes, Escape cancels.** Enter does nothing during the first half second, nor while it is held down, so a paste followed at once by Enter is not accepted unread. A click outside cancels.
- **The text goes only to the pane it was pasted into**, if it still has the focus. How it is sent is decided when it is accepted: if the editor is active by then, the text goes into it.

## Alternatives considered

- **Removing the line breaks.** Changes what the user pasted, and joins commands that were apart.
- **Asking always.** The question would be accepted by habit, also where it protects from nothing.
- **A setting to turn it off.** Left for when someone needs it.

## Consequences

- Programs without bracketed paste ask at every paste of several lines.
- Output can turn the bracketed paste mode on behind another program or shell that does not know it, which keeps the question from being asked: what runs decides the mode, and Woop cannot tell who set it.
- Text in other alphabets is hard to read in the question.
