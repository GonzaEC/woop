## Install

| System | Package | |
| --- | --- | --- |
| Windows 10 and 11, x86_64 | `woop-@VERSION@-windows-x86_64.zip` | Unzip it and run `powershell -ExecutionPolicy Bypass -File install.ps1` in its folder. |
| macOS 11 or newer, Apple silicon and Intel | `woop-@VERSION@-macos-universal.zip` | **Experimental, not tried yet.** Unzip it and move `Woop.app` to Applications. |
| Linux, x86_64 | `woop-@VERSION@-linux-x86_64.tar.gz` | **Experimental, not tried yet.** Unpack it and run `./install.sh` in its folder. |

The packages are not signed. Windows may say that it protected your computer the first time Woop opens ("More info", then "Run anyway"); macOS refuses to open it until you open it from its menu (Control-click, then Open).

## Check what you downloaded

Each file's SHA-256 is in `SHA256SUMS`:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

GitHub also records that each package was built from this repository by its release workflow:

```sh
gh attestation verify woop-@VERSION@-windows-x86_64.zip --repo GonzaEC/woop
```
