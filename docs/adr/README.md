# Architecture Decision Records

This directory records the significant technical decisions made in Woop: what was decided, why, and what it costs. Each record is short, immutable once accepted, and numbered in order.

A decision that changes an earlier one does not edit it. A new record is added, and the old one is marked **Superseded by** the new record.

## When to write one

Write an ADR when a change:

- adds a dependency that shapes the architecture (UI framework, parser, async runtime...)
- changes crate boundaries or how crates communicate
- sets a cross-cutting rule (threading, error handling, configuration format, privacy)
- would make a new contributor ask "why was it done this way?"

Start from [the template](template.md) and add the record to the index below in the same pull request.

## Index

| # | Title | Status |
| --- | --- | --- |
| [0001](0001-record-architecture-decisions.md) | Record architecture decisions | Accepted |
| [0002](0002-use-rust.md) | Use Rust as the implementation language | Accepted |
| [0003](0003-native-gpu-ui-with-iced.md) | Native GPU-rendered interface with iced | Accepted |
| [0004](0004-layered-cargo-workspace.md) | Layered Cargo workspace | Accepted |
| [0005](0005-terminal-emulation-library.md) | Reuse an existing terminal emulation library | Accepted |
| [0006](0006-portable-pty.md) | portable-pty for pseudo-terminals | Accepted |
| [0007](0007-dedicated-pty-reader-thread.md) | Read process output on a dedicated thread | Accepted |
| [0008](0008-no-accounts-no-telemetry.md) | No accounts, no telemetry, optional bring-your-own AI | Accepted |
| [0009](0009-pull-requests-gated-by-ci.md) | Pull requests gated by cross-platform CI | Accepted |
| [0010](0010-screen-snapshots-and-wakeups.md) | Render from screen snapshots, woken by output notifications | Accepted |
| [0011](0011-shell-integration-and-command-blocks.md) | Shell integration marks and command blocks anchored to logical lines | Accepted |
| [0012](0012-security-tests-performance-priorities.md) | Put security first, then tests, then performance | Accepted |
| [0013](0013-bound-the-cost-of-program-output.md) | Bound the cost and the reach of program output | Accepted |
| [0014](0014-property-based-robustness-tests.md) | Test untrusted input with property-based robustness tests | Accepted |
| [0015](0015-write-input-on-a-dedicated-thread.md) | Write process input on a dedicated thread | Accepted |
| [0016](0016-command-editor-at-the-prompt.md) | Edit commands in Woop's own editor while the shell waits at a prompt | Accepted; refined by 0017, 0023, 0026 |
| [0017](0017-command-editor-key-handling.md) | Decide the command editor's keys when they are handled, and bound what it holds | Accepted |
| [0018](0018-per-session-mark-token.md) | Trust only shell integration marks carrying a per-session token | Accepted |
| [0019](0019-tabs-and-split-panes.md) | Organise sessions in tabs of split panes | Accepted; refined by 0021, 0022 |
| [0020](0020-toml-configuration.md) | Configure Woop with a TOML file that reloads while it runs | Accepted; refined by 0021 |
| [0021](0021-configurable-keybindings.md) | Let the configuration change Woop's shortcuts | Accepted |
| [0022](0022-working-directory-from-signed-marks.md) | Open new panes in the shell's directory, reported in signed marks | Accepted; refined by 0025 |
| [0023](0023-history-and-path-completions.md) | Complete commands from the history and paths from the shell's directory | Accepted; refined by 0025 |
| [0024](0024-command-specifications.md) | Complete subcommands and options from command specifications | Accepted; refined by 0025 |
| [0025](0025-completion-refinements-from-the-milestone-6-audit.md) | Refine completion after the milestone 6 audit | Accepted |
| [0026](0026-output-above-the-command-editor.md) | Draw the output just above the command editor | Accepted; refined by 0029 |
| [0027](0027-one-visual-language-for-the-window.md) | Use one visual language for tabs, blocks, panels and notices | Accepted; refined by 0029, 0030 |
| [0028](0028-default-theme-deep-ink-with-a-teal-accent.md) | Make the default theme deep ink with a teal accent | Superseded by 0035 |
| [0029](0029-interface-refinements-from-the-milestone-7-audit.md) | Refine the interface after the milestone 7 audit | Accepted |
| [0030](0030-sessions-sidebar.md) | Show sessions in a sidebar | Accepted; refined by 0035 |
| [0031](0031-agent-sessions.md) | Run command-line agents in sessions of their own | Accepted |
| [0032](0032-draw-symbols-and-block-elements.md) | Draw symbols with fallback fonts and block elements as shapes | Accepted; refined by 0034 |
| [0033](0033-agent-state-from-output.md) | Work out what an agent is doing from its output | Accepted |
| [0034](0034-bound-the-shaping-of-symbols.md) | Bound the shaping of symbols | Accepted |
| [0035](0035-studio-interface.md) | Give the interface its own type, icons and frame | Accepted |
| [0036](0036-settings-write-the-configuration.md) | Let the settings write the configuration file | Accepted |
| [0037](0037-search-and-sticky-commands.md) | Search the output and keep commands in view | Accepted |
| [0038](0038-colours-and-suggestions-in-the-editor.md) | Colour the command and suggest the rest of it | Accepted |
| [0039](0039-remember-sessions.md) | Remember the sessions | Accepted |
| [0040](0040-prompts-stand-back.md) | Let prompts stand back | Accepted |
| [0041](0041-bound-output-by-bytes-and-time.md) | Bound waiting output by bytes, and pumps also by time | Accepted |
| [0042](0042-list-of-commands.md) | List the commands of a terminal | Accepted |
| [0043](0043-desktop-notifications.md) | Say on the desktop when an agent needs the user | Accepted |
| [0044](0044-keys-and-arguments-that-go-astray.md) | Keep keys and arguments from going astray | Accepted |
| [0045](0045-check-what-ci-downloads.md) | Check what CI downloads | Accepted |
| [0046](0046-nothing-waits-without-limit.md) | The window waits for nothing without a limit | Accepted |
| [0047](0047-run-only-what-was-checked.md) | Run only what was checked | Accepted |
| [0048](0048-allow-what-is-known-to-be-safe.md) | Allow what is known to be safe in a batch file's path | Accepted |
| [0049](0049-ask-before-a-paste-that-runs.md) | Ask before a paste that runs | Accepted |
| [0050](0050-believe-the-paste-mode-only-from-who-set-it.md) | Believe the paste mode only from who set it | Accepted |
| [0051](0051-close-the-security-list.md) | Close the list of small security items | Accepted |
| [0052](0052-the-editor-follows-what-is-shown.md) | The editor follows what is shown | Accepted |
| [0053](0053-what-is-shown-is-what-acts.md) | What is shown is what acts | Accepted |
| [0054](0054-share-the-time-and-the-memory.md) | Share the time and the memory | Accepted |
| [0055](0055-shells-on-ci.md) | Install the shells CI does not have | Accepted |
| [0056](0056-after-the-final-review.md) | After the final review | Accepted |
| [0057](0057-after-the-last-look.md) | After the last look | Accepted |
| [0058](0058-packages-from-ci.md) | Build the packages in CI and publish them by hand | Accepted |
| [0059](0059-a-typeface-for-the-grid.md) | Bundle a typeface for the grid | Accepted |
| [0060](0060-agents-first-in-the-sidebar.md) | List agents first in the sidebar, with filters and a search | Accepted |
| [0061](0061-archive-sessions.md) | Archive sessions, keeping only what they were | Accepted |
| [0062](0062-rounded-window-corners.md) | Round the window's corners on Windows 11 | Accepted |
| [0063](0063-blocks-with-a-status-edge.md) | Mark each block with an edge of its status | Accepted |
| [0064](0064-a-composer-for-the-command-editor.md) | Polish the command editor into a composer | Accepted |
| [0065](0065-settings-in-grouped-cards.md) | Group the settings in cards | Accepted |
| [0066](0066-more-themes-and-the-height-of-rows.md) | Six more themes, and the height of rows as a setting | Accepted |
| [0067](0067-one-shape-a-steady-cursor-and-a-first-welcome.md) | One shape for every card, a steady cursor and a first welcome | Accepted |
| [0068](0068-fixes-from-the-milestone-14-audit.md) | Fixes from the milestone 14 audit | Accepted |
| [0069](0069-low-findings-of-the-milestone-14-audit.md) | Low findings of the milestone 14 audit | Accepted |
| [0070](0070-a-setup-program-for-windows.md) | A setup program for Windows | Accepted |
