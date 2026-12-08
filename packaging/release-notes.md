## Install

| System | Package | |
| --- | --- | --- |
| Windows 10 and 11, x86_64 | `woop-@VERSION@-windows-x86_64-setup.exe` | Open it and follow the wizard. To remove Woop, use the list of installed programs. |
| Windows 10 and 11, x86_64 | `woop-@VERSION@-windows-x86_64.zip` | Without the wizard: unzip it and run `powershell -ExecutionPolicy Bypass -File install.ps1` in its folder. |
| macOS 11 or newer, Apple silicon and Intel | `woop-@VERSION@-macos-universal.zip` | **Experimental, not tried yet.** Unzip it and move `Woop.app` to Applications. |
| Linux, x86_64 | `woop-@VERSION@-linux-x86_64.tar.gz` | **Experimental, not tried yet.** Unpack it and run `./install.sh` in its folder. |

The packages are not signed yet:

- **Windows** may say that it protected your computer the first time the setup or Woop opens: choose "More info", then "Run anyway".
- **macOS** refuses to open it the first time. Then, in System Settings, under Privacy & Security, choose "Open Anyway" for Woop.

## Check what you downloaded

Each file's SHA-256 is in `SHA256SUMS`:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

GitHub also records that each package was built by the release workflow of this repository, from this version's tag:

```sh
gh attestation verify woop-@VERSION@-windows-x86_64-setup.exe --repo GonzaEC/woop \
  --signer-workflow GonzaEC/woop/.github/workflows/release.yml \
  --source-ref refs/tags/v@VERSION@
```
