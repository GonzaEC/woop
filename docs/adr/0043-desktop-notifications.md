# 0043. Say on the desktop when an agent needs the user

- **Status:** Accepted; notifications that wait changed by [0044](0044-keys-and-arguments-that-go-astray.md)
- **Date:** 2026-11-30

## Context

While the window is in the background, an agent that needs the user only marks the taskbar ([ADR 0033](0033-agent-state-from-output.md)). What agents print decides when they seem to need the user, and it is untrusted: a file or a page they show can hold a bell or a notice.

## Decision

- **Off unless the user turns it on** (`interface.notifications`), and only while the window is in the background.
- **Nothing the agent printed is shown.** A notification has the session's name, given by the user or by the agent's preset, and the directory it was started in, both cleaned and at most 64 characters. Notifications outlive the window: the system keeps them in a list and may show them on a locked screen.
- **There are few of them**: one each 5 seconds at most, one each minute for the same session, and one at a time while the system takes it.
- **Clicking one shows the agent**, if it still runs, and brings the window forward. It never leaves the user in a shell that shares its tab. Nothing is typed or run.
- **Windows only for now**, with `tauri-winrt-notification`. It is shown from a thread of its own, since the system's service may take its time. The installer registers the identity (`Woop.Terminal`) under which the system shows them; without it nothing is shown.

## Alternatives considered

- **Showing the agent's notice**, as its card does. Any text printed could then be written on the desktop.
- **A crate for every platform.** On macOS it compiles code in another language at build time, and on Linux it brings a second version of the D-Bus crates. Those platforms keep the mark on the taskbar or the Dock.
- **Calling the system directly.** It needs `unsafe`, which Woop's code does not have.
- **Running PowerShell to show it.** Starts a program for each notification.

## Dependency

`tauri-winrt-notification` 0.8.1 (MIT or Apache-2.0), and through it `windows-version` 0.1.7, of the same project as the `windows` crates already in the tree. Widely used and released this year; no advisories. Both were read: no network, files or programs, no build script, no macros, no `unsafe` in the first, and in the second the calls that read the version of the system. On Windows they also bring a second version (0.62) of the `windows` crates, which were in the lock file but not compiled there: bindings with much `unsafe`, and two procedural macros, all of that same project. The program grows by 70 KB. The text is set through the system's interface, never by joining markup.

## Consequences

- A forged bell can still cause a notification, with a fixed text, at most once per minute and session.
- A copy that was not installed shows none.
- Bringing the window forward makes the window library press and release Alt, which the window in front receives.
- A session that asks within the intervals is not announced later, even if it goes on waiting; the taskbar is marked all the same.
