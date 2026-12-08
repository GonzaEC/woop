# Installing Woop

Each [release](https://github.com/GonzaEC/woop/releases) has a package for each system, `SHA256SUMS` with their checksums, and GitHub's record of where each was built ([ADR 0058](../docs/adr/0058-packages-from-ci.md)). Check what you downloaded before you open it:

```sh
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify <package> --repo GonzaEC/woop \
  --signer-workflow GonzaEC/woop/.github/workflows/release.yml --source-ref refs/tags/v<version>
```

The packages are not signed yet: the first time Woop opens, Windows says that it protected your computer ("More info", then "Run anyway"), and macOS refuses it until you choose "Open Anyway" for it in System Settings, under Privacy & Security.

## Windows

Download `woop-<version>-windows-x86_64-setup.exe` and open it. It installs Woop for your user in `%LOCALAPPDATA%\Programs\Woop`, with a shortcut in the Start menu (and on the desktop, if you choose it), in English or Spanish. It needs no administrator. Open the setup of a newer version to update; it offers to close Woop if it is open.

To remove it, use the list of installed programs of Windows. Settings and remembered sessions stay.

### From the zip

Unzip `woop-<version>-windows-x86_64.zip` and run, in its folder:

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1
```

It installs Woop for your user in `%LOCALAPPDATA%\Programs\Woop`, with a shortcut in the Start menu. It needs no administrator. Run the one of a newer package, with Woop closed, to update.

To remove it, use the list of installed programs of Windows, or run `uninstall.ps1` in that folder. Settings and remembered sessions stay. The setup replaces an installation made this way in the same folder; the script refuses a folder where the setup installed Woop.

### From the repository

With [Rust](https://www.rust-lang.org/tools/install) installed, the same script builds the optimized version first:

```powershell
powershell -ExecutionPolicy Bypass -File installer\windows\install.ps1
```

## macOS (experimental)

Unzip `woop-<version>-macos-universal.zip` and move `Woop.app` to Applications. It runs on macOS 11 or newer, on Apple silicon and Intel.

## Linux (experimental)

Unpack `woop-<version>-linux-x86_64.tar.gz` and run `./install.sh` in its folder. It installs Woop for your user in `~/.local/bin`, with its icon and its entry in the menu of applications; `./install.sh --remove` removes them.

## How the packages are made

A tag such as `v0.1.0` makes them, in `.github/workflows/release.yml`, with the scripts in [`packaging`](../packaging), the setup for Windows with Inno Setup 6 ([ADR 0070](../docs/adr/0070-a-setup-program-for-windows.md)): they end in a draft release that a person publishes by hand.

## The icon

`make-icon.ps1` draws it into `crates/woop-app/icons`. Run it only when the drawing changes.
