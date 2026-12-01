# 0036. Let the settings write the configuration file

- **Status:** Accepted
- **Date:** 2026-11-30

## Context

The configuration was only read ([ADR 0020](0020-toml-configuration.md)), and changing it meant editing a file. Woop needs settings in the window, without taking the file away from those who edit it: their comments and order must survive.

## Decision

- **The file stays the only source.** Each change in the settings is saved at once and applied by reading the file again, so both never differ.
- **One setting at a time**, with `toml_edit`, which keeps everything else as it was written. It comes from the same repository as `toml`, and was already in the dependency tree.
- **Nothing broken is written.** A file that is not valid is not touched, and the result must be accepted by Woop before it is saved.
- **Written safely.** A new file, private to the user and created only if its name is free, takes the old one's place in one step. A symbolic link is followed, so a file kept elsewhere stays linked. The checks made when reading are made on the file that is replaced.
- **What can be set:** theme, font, animations, shell, agents and shortcuts.
- **Animations** (`interface.animations`) move the palette in as it opens. Frames are drawn only during that movement, never at rest.
- **More themes:** `ink`, `dusk` and `paper`, besides `dark` and `light`.

## Alternatives considered

- **Writing the file from the settings in memory** would lose comments and whatever Woop does not know.
- **A second file for the settings** would make it unclear which one applies.

## Consequences

- A change made in an editor and not saved yet is overwritten by that editor, or the other way round: the last to save wins.
- Replacing the file does not keep unusual permissions or owners; it is always private to the user.
- Colours the user set in the file still apply over any theme chosen in the settings.
