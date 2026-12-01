# Installing Woop

## Windows

From the repository's folder, with [Rust](https://www.rust-lang.org/tools/install) installed:

```powershell
powershell -ExecutionPolicy Bypass -File installer\windows\install.ps1
```

It builds the optimized version and installs it for your user in `%LOCALAPPDATA%\Programs\Woop`, with a shortcut in the Start menu. It needs no administrator. Run it again, with Woop closed, to update.

To remove it, use the list of installed programs of Windows, or run `uninstall.ps1` in that folder. Settings and remembered sessions stay.

## The icon

`make-icon.ps1` draws it into `crates/woop-app/icons`. Run it only when the drawing changes.
