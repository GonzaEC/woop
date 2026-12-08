# 0070. A setup program for Windows

- **Status:** Accepted
- **Date:** 2026-12-08

## Context

On Windows, Woop is installed with a PowerShell script from the zip of each release ([ADR 0058](0058-packages-from-ci.md)). It works, but it asks people to open PowerShell in a folder and type a command with `-ExecutionPolicy Bypass`, which is unusual for a desktop program and looks alarming to those who do not read scripts. People expect to download one file and open it.

## Decision

We will build a setup program, `woop-<version>-windows-x86_64-setup.exe`, with Inno Setup 6, next to the zip in every release.

- **For the current user only.** It needs no administrator, installs into `%LOCALAPPDATA%\Programs\Woop` like the script, and writes only to the user's own folders and registry: the Start menu shortcut, an optional desktop shortcut, the identity of notifications and its entry in the list of installed programs, whose uninstaller removes what it installed. Settings and remembered sessions stay.
- **In English and Spanish**, chosen from the system's language.
- **Never over a folder that holds something else.** Like the script, it refuses a folder with files that are not Woop's, whose files it would overwrite and remove with Woop. The identity of notifications is removed with Woop only while it still names this installation.
- **It replaces an installation by the script in the same folder**: it removes the script's uninstaller and its entry, so Woop is listed once. The script, in turn, refuses a folder holding the setup's uninstaller, as it refuses any foreign file.
- **Built in CI from the runner's own Inno Setup.** The Windows runners of GitHub come with Inno Setup 6, so nothing is downloaded for it. `packaging/windows-setup.ps1` takes the compiler by its full path and refuses it unless it is signed by the publisher of Inno Setup (Pyrsys B.V.) and is at least version 6.3, whose setups load libraries only from the system: a setup is opened from a downloads folder, where anything may lie next to it. The setup is checksummed and attested like every package.
- **The zip and the script stay**, for those who prefer them, for installing elsewhere and for building from the repository.

## Alternatives considered

- **An MSI package (WiX).** The standard for deployment in organisations, but its wizard is plain, its definition is far longer, and it would be one more tool to download in CI.
- **A small launcher for the script (`install.cmd`).** No new tool, but people still meet a console window and the execution policy.
- **Downloading a newer Inno Setup in CI.** Its site publishes no checksums, only a signature; the runner's copy is maintained by GitHub and needs no download.

## Consequences

- Installing is one download and a wizard; uninstalling is in the list of installed programs, as people expect.
- The version of Inno Setup follows the runner image, not this repository: a new one could change the result. Only its compiler's signature is checked, not the libraries next to it: what runs before it in the same job (the build) could already change the program itself. The setup is built on every pull request that changes packaging, so a break is seen before a release.
- The setup is not signed yet: Windows warns the first time it opens, as it does for the program. Signing needs a certificate, which costs money.
- `packaging/woop.iss` must list every file the program needs, as `packaging/windows.ps1` and the script do.
