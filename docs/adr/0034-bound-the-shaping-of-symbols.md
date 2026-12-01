# 0034. Bound the shaping of symbols

- **Status:** Accepted
- **Date:** 2026-11-29

## Context

[ADR 0032](0032-draw-symbols-and-block-elements.md) draws symbols with fallback fonts. The first time a character is shaped this way, every installed font may be tried, about a third of a millisecond when none has it. Program output chooses the characters, so one large screen of characters no font has froze the window for over ten seconds.

Counting symbols does not bound this. A cell can hold several characters, each searched for separately, while a character that a font has takes about two microseconds. A limit low enough for the first delays ordinary text.

## Decision

- **Time is what is limited.** A symbol is tried once, outside the drawing, and timed. If no font has it, it is always drawn with the main font only, which is cheap. Otherwise it is drawn with fallback fonts, and its time counts each time it appears again.
- **One budget for the window.** Trying and drawing new symbols may take 16 ms in a burst and a quarter of the time after that, over all panes. The rest wait, drawn with the main font, and a timer looks again only while the shown panes have symbols that wait.
- **Ordinary symbols do not wait.** Up to 256 symbols that were tried before and take at most 20 microseconds appear at once on a screen, whatever time is left.
- **A screen is limited too.** Its symbols may take 50 ms in all, which is spent at once if the window's text cache is lost.
- **Allowed symbols are always drawn**, even in the background's colour. Otherwise output could hide and reveal them to have them all shaped again.
- **Names of sessions** come from programs. They are cut to 32 characters, and characters no font has, or that take long, show as `?`. If the whole name takes over a millisecond, all its characters other than ASCII do.
- **What is owed is bounded** by one burst, so nobody waits long once the output that spent it stops.
- **Memory.** At most 65,536 symbols are remembered, and a snapshot copies at most 8 combining marks per cell.

## Alternatives considered

- **Counting symbols** (64 every 50 ms, 1,024 per screen). Crafted cells cost six times the assumed time, and ordinary pages of ideographs were delayed and cut.
- **Shaping on another thread.** The fonts are behind one lock that drawing needs too.
- **Only the main font.** It would bring back the missing symbols that ADR 0032 fixed.

## Consequences

- Ordinary screens are complete on their first frame, pages of ideographs included.
- A symbol costs twice the first time it appears: once to try it, once to draw it.
- A slow trial is not interrupted, so a burst can exceed its time by one symbol, or by the loading of a font the first time it is needed.
- A name with a character not tried yet may show `?` for it until the window is drawn again.
- The emulator still stores every combining mark; bounding that is in the roadmap.
