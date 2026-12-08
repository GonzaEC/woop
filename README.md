<div align="center">

# Woop

**A fast, GPU-accelerated terminal for daily work with the shell and with command-line agents.**

[![CI](https://github.com/GonzaEC/woop/actions/workflows/ci.yml/badge.svg)](https://github.com/GonzaEC/woop/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

<img src="docs/images/blocks-dark.png" alt="Woop with the sessions sidebar, three commands as blocks (one failed, marked in red with its exit code) and the command editor below" width="880">

</div>

> [!NOTE]
> Woop is close to its first release, 0.2.0. Windows is where it is developed; macOS and Linux pass the same automated tests, but have hardly been tried by hand. The [roadmap](docs/roadmap.md) lists what is left.

## Why Woop

- **Secure by design.** Security comes first. Output from programs and remote machines is treated as untrusted input, and features that would let it act on your behalf are opt-in. Woop's own code contains no `unsafe`. See the [priorities](docs/adr/0012-security-tests-performance-priorities.md) and the [security policy](SECURITY.md).
- **Reliable.** Every change is tested on Windows, macOS and Linux, including real shells, before it is merged.
- **Fast.** Native Rust with GPU rendering, and bounded work however much a program prints.
- **Lightweight.** A single program of about 14 MB, with no bundled browser engine. It does no work while the shell is idle.
- **Private.** No account, no sign-in, no telemetry. Woop itself connects to nothing.

## Features

**Commands as blocks.** Each command and its output form a block with its result and duration. Copy the command or the output, edit and run it again, collapse it, jump between blocks or to those that failed, search in the output, and find any command in a list. The command stays in view while you read a long output.

**An editor for the command line.** Several lines, a free cursor, selection and the usual shortcuts. Commands are coloured as you type, with suggestions from your history and from what the command takes. Tab completes paths, history, and the subcommands and options of `git`, `cargo`, `rustup`, `npm`, `docker`, `kubectl`, `ssh`, `scp`, `gh` and `pip`; you can add your own in TOML.

**Sessions.** A sidebar lists them by project, with their directory and state. Tabs, splits and the last run's sessions come back when Woop opens.

**Agents.** Command-line agents run in sessions of their own. Woop shows whether each works or waits for you, takes you to the next one that needs you, and can say so on the desktop (Windows). It brings no model and no agent of its own.

**A palette and settings.** Reach every action from the keyboard with Ctrl+Shift+P (Cmd+Shift+P on macOS). Themes, fonts, shell, agents and shortcuts change from a view in the window, and are kept in a plain TOML file you can also edit by hand.

**Care with what runs.** Pasted text loses its control characters, and Woop asks before pasting lines that would run at once. Programs cannot touch the clipboard, nor forge blocks. Programs are started by their full path, never from the current folder.

## Screenshots

<table>
  <tr>
    <td><img src="docs/images/blocks-light.png" alt="The same session in the light Frost theme"></td>
    <td><img src="docs/images/palette.png" alt="The command palette, listing actions with their shortcuts"></td>
  </tr>
  <tr>
    <td align="center">Eleven built-in themes, dark and light</td>
    <td align="center">Every action from the palette</td>
  </tr>
  <tr>
    <td><img src="docs/images/settings-themes.png" alt="The settings, with the gallery of themes"></td>
    <td><img src="docs/images/welcome.png" alt="The welcome of the first start, offering the themes"></td>
  </tr>
  <tr>
    <td align="center">Settings in the window, kept in a TOML file</td>
    <td align="center">A short welcome on the first start</td>
  </tr>
</table>

## Shells

| Shell | Blocks and command editor |
| --- | --- |
| Windows PowerShell 5.1 and PowerShell 7 | Yes |
| bash 3.2 and later (also Git Bash), zsh, fish | Yes |
| Others, such as `cmd.exe` | Work as in any terminal, without them |

The integration loads on its own, after your configuration, and changes none of your files. Automated tests run Windows PowerShell, PowerShell 7, bash, zsh, and fish on Linux.

## Installing

Packages for Windows, macOS and Linux come with each [release](https://github.com/GonzaEC/woop/releases), with their checksums; those for macOS and Linux are experimental for now. They install for your user, with no administrator: see [installer](installer/README.md). On Windows, download the setup (`woop-<version>-windows-x86_64-setup.exe`) and open it. The zip holds an installation script instead, which, run from the repository, builds Woop first.

## Building from source

Requirements:

- [Rust](https://rustup.rs) (stable, 1.92 or later)
- **Windows:** Microsoft C++ Build Tools with the "Desktop development with C++" workload
- **macOS:** Xcode Command Line Tools
- **Linux:** a C toolchain, and a graphics driver with Vulkan or OpenGL to run it

```sh
git clone https://github.com/GonzaEC/woop.git
cd woop
cargo run --release
```

On Windows, if the compiler crashes with `STATUS_STACK_BUFFER_OVERRUN`, set `$env:RUST_MIN_STACK = 67108864` and build again.

## Documentation

- [Configuration](docs/configuration.md): settings, shortcuts, agents and completions
- [Architecture](docs/architecture.md): how the pieces fit together
- [Decision records](docs/adr/README.md): why it is built this way
- [Roadmap](docs/roadmap.md): what is done and what is left
- [Security policy](SECURITY.md)

| Path | Purpose |
| --- | --- |
| `crates/woop-app` | Application: window, rendering and user interface |
| `crates/woop-term` | Terminal emulation: VT parsing, screen grid and command blocks |
| `crates/woop-pty` | Cross-platform pseudo-terminal management |
| `crates/woop-config` | Configuration, themes and keybindings |
| `crates/woop-ai` | Empty, kept for optional assistant providers |

To see the terminal core in action without a window:

```sh
cargo run -p woop-term --example headless -- "echo hello"
```

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

## License

Woop is released under the [MIT License](LICENSE).
