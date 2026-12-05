# Configuration

Woop reads its settings from `config.toml`:

| Platform | Location |
| --- | --- |
| Windows | `%APPDATA%\woop\config.toml` |
| macOS and Linux | `$XDG_CONFIG_HOME/woop/config.toml`, or `~/.config/woop/config.toml` |

The file is optional. The settings (Ctrl+, or Cmd+,) change it, one setting at a time, and keep the rest as it is written, comments included ([ADR 0036](adr/0036-settings-write-the-configuration.md)). Changes apply while Woop runs, within about two seconds: colours and the font at once in every pane, the shell in panes opened afterwards. If the file has a mistake, Woop keeps the settings it was using and shows the error at the top of the window until the file is fixed.

Every setting is optional. A complete example:

```toml
[font]
family = "Cascadia Mono"   # default: JetBrains Mono, which comes with Woop
size = 13                  # 6 to 72; default: 13
line_height = 1.4          # height of a row, 1 to 2; default: 1.4

[shell]
program = "pwsh.exe"       # default: your usual shell
args = ["-NoLogo"]

[interface]
animations = true          # short movements when menus open
restore = true             # open the terminals of the last run (archived sessions are kept either way)
notifications = false      # Windows: say on the desktop when an agent needs you

[colors]
theme = "dark"             # dark: "dark" (default), "ink", "dusk", "forest", "mist",
                           # "ember", "midnight"; light: "light", "paper", "frost", "sage"
# Any of these replace the theme's colour, written as #rrggbb.
foreground = "#d9dadd"
background = "#1d1f22"
cursor = "#7fa7e0"
selection = "#34415a"
# The 16 ANSI colours: black, red, green, yellow, blue, magenta, cyan,
# white, then their bright variants in the same order.
ansi = [
  "#2b2d31", "#e0736b", "#62b58a", "#e5a35b", "#7fa7e0", "#b79ad6", "#6fb8b8", "#c8cacf",
  "#85888f", "#ec9089", "#84cba5", "#efbd85", "#a1bfec", "#cdb7e4", "#8fd0d0", "#f2f3f5",
]
```

`cursor` is also the interface's accent: the focused pane and the chosen completion. The yellow of `ansi` (the fourth colour) marks notices. The surfaces of the window, the editor and the menus are derived from `background` and `foreground`. The colour of failed commands comes from the theme.

Unknown settings are reported as mistakes, so a misspelt name does not go unnoticed.

## Shortcuts

The `[keys]` table gives an action a new shortcut, or removes it with `"none"`. The command palette (Ctrl+Shift+P, Cmd+Shift+P on macOS) shows each action's shortcut in effect.

```toml
[keys]
focus-left = "Ctrl+Alt+Left"         # instead of Alt+Left
focus-right = "Ctrl+Alt+Right"
copy-last-command = "Ctrl+Shift+Y"   # a command that has no shortcut by default
split-down = "none"                  # no shortcut
```

Actions: `new-tab`, `close-pane`, `next-tab`, `previous-tab`, `split-right`, `split-down`, `focus-left`, `focus-right`, `focus-up`, `focus-down`, `command-palette`, `copy-last-command`, `copy-last-output`, `toggle-last-output`, `previous-block`, `next-block`, `copy-selection`, `paste`, `scroll-to-bottom`, `copy-config-path`, `reload-config`, `toggle-sidebar`, `next-attention`, `rename-session`, `settings`, `search`, `previous-failed`, `next-failed`, `commands`, `search-sessions`.

A shortcut is written as modifiers and a key joined by `+`: modifiers `Ctrl`, `Alt` (or `Option`), `Shift`, `Cmd` (or `Super`, `Win`); keys a character, `F1` to `F12`, or `Up`, `Down`, `Left`, `Right`, `Tab`, `Enter`, `Space`, `Escape`, `Backspace`, `Delete`, `Insert`, `Home`, `End`, `PageUp`, `PageDown`. A shortcut must include Ctrl, Alt or Cmd, so that it cannot take a key used for typing, and Ctrl+Alt with a character is refused because it types characters on many keyboards (AltGr). Giving an action a shortcut that another action had moves it to the new action; giving two actions the same shortcut in `[keys]` is a mistake. The platform's copy and paste keys always work; `copy-selection` and `paste` add more.

Some shortcuts take keys from the shell: Ctrl+C interrupts a command, Ctrl+D ends input, Ctrl+Z suspends, Ctrl+R searches the history. Woop allows them, but the shell no longer receives them. On macOS, Option with a character types characters (å, @), so such shortcuts are ignored there. A shortcut with a symbol that needs Shift on your keyboard is written with the symbol Shift produces (`Ctrl+Shift+!`, not `Ctrl+Shift+1`).

On macOS and Linux, the shell runs without blocks or command editor if others could change `~/.cache/woop` (or `$XDG_CACHE_HOME/woop`) or a directory above it. Woop also ignores the configuration file if other users could change it or any directory above it, since it chooses the program Woop starts (`chmod 600` on the file, and `chmod go-w` on the directories, fix it). The shell program must be an absolute path or a name found in `PATH`; if it cannot start, the pane opens your default shell and says why.

Command blocks and the command editor need Woop's shell integration, which loads only with shell arguments known not to keep it from running: `-NoLogo` and `-NoProfile` for PowerShell, `-i` for bash, `-i`, `-l` and `--login` for zsh and fish. With any other argument (a login bash, `-Command`, `-c`), the shell starts without it, as in a plain terminal.

The decisions behind this are in [ADR 0020](adr/0020-toml-configuration.md).

## Agents

Command-line agents run in sessions of their own: `New agent` at the bottom of the sidebar lists those installed, and choosing one opens it in the focused session's directory. Their sessions are listed with the others, by project, with what they are doing. Without an `[[agents]]` list, Woop offers Claude Code (`claude`), Codex (`codex`) and Gemini (`gemini`) when their programs are found in `PATH`. A list replaces them:

```toml
[[agents]]
name = "Claude Code"
program = "claude"

[[agents]]
name = "Reviewer"
program = "claude"
args = ["--model", "opus"]
```

`program` is looked up like the shell's: an absolute path, or a name found in the absolute directories of `PATH` (on Windows with an extension from `PATHEXT`). An agent that cannot start is reported, and no shell is opened in its place. See [ADR 0031](adr/0031-agent-sessions.md).

Each card says whether its agent is working or waiting for you, worked out from when it prints ([ADR 0033](adr/0033-agent-state-from-output.md)). Agents that ring the bell or send desktop notices (OSC 9 or 777) are noticed sooner, and their last notice is shown on the card; many have a setting for it.

## Completion specifications

Tab in the command editor completes the subcommands, options and arguments of commands that have a specification. Woop includes specifications for `git`, `cargo`, `rustup`, `npm`, `docker`, `kubectl`, `ssh`, `scp`, `gh` and `pip`. You can add your own, or replace an included one, with TOML files in the `completions` directory next to `config.toml`. A file whose `name` matches an included specification replaces it. Woop reads them when it starts and when you reload the configuration. The settings list those in use, which are yours, and what is wrong with a file that cannot be used.

```toml
# completions/deploy.toml
name = "deploy"
aliases = ["dp"]
description = "Deploy the site"
options = [
  { names = ["-v", "--verbose"], description = "More output", global = true },
  { names = ["-c", "--config"], description = "Configuration file", args = "file" },
]

[[subcommands]]
name = "push"
description = "Upload a build"
args = ["staging", "production"]

[[subcommands]]
name = "rollback"
description = "Go back to a release"
args = "git-tag"
```

- `name`, `aliases`, `description`: the command, its other names, and what the list shows next to it. Names are single words.
- `options`: each with its spellings in `names`, a `description`, an optional `args` for the value it takes as the next word, and `global = true` if it also applies after the subcommands.
- `subcommands`: nested commands, with the same fields; nest them with `[[subcommands.subcommands]]`.
- `args`: what the arguments are. It is either a list of values or one of these kinds:
  - `path`, `file` or `directory`;
  - `text`: nothing to complete;
  - `git-branch`, `git-tag`, `git-ref` or `git-remote`: read from the files of the git repository the shell is in;
  - `ssh-host`: the hosts named in `~/.ssh/config`.
- `rest`: what the second and later arguments are, in the same form, when they differ from the first (`git push` takes a remote, then branches: `args = "git-remote"`, `rest = "git-branch"`). After `--`, arguments complete as paths.

A specification only describes a command; Woop never runs anything to complete it. Values are read from files, without running git, and on Windows never through links to network shares. A file that cannot be used is reported and skipped, and the others still apply. Like `config.toml`, these files are ignored on macOS and Linux if other users could change them or the directory they are in. See [ADR 0024](adr/0024-command-specifications.md) and [ADR 0025](adr/0025-completion-refinements-from-the-milestone-6-audit.md).
