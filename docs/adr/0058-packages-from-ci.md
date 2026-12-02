# 0058. Build the packages in CI and publish them by hand

- **Status:** Accepted
- **Date:** 2026-12-01

## Context

Woop could only be installed by building it, which needs Rust and several minutes. A release needs packages anyone can install, made so that whoever downloads one can check where it came from. Signing them costs money every year, and nobody has tried Woop on macOS or Linux yet.

## Decision

- **A tag such as `v0.1.0` makes the packages** in a workflow of its own (`release.yml`), from the sources alone: `--locked`, no cache, on GitHub's runners. The tag must name the version in `Cargo.toml`, in numbers only, and be on `main`.
- **Only the owner may create, move or delete `v*` tags**, by a rule of the repository: a tag also chooses the copy of the workflow that runs, so a check inside it stops mistakes, not someone with write access.
- **Packages:**
  - Windows, x86_64: a zip with the program and its installer, which now installs a program next to it, or builds one from the repository as before.
  - macOS, 11 or newer: `Woop.app` for Apple silicon and Intel in one, in a zip.
  - Linux, x86_64: a tar.gz with the program, its icon, its entry for the menu of applications and an installer for the current user. It is built on the oldest runner, so that it runs on systems with an older C library.
- **macOS and Linux are experimental** until a person has tried them, and the notes of the release say so.
- **Unsigned.** On macOS, the bundle is signed for the machine only, as Apple silicon requires, with no developer identity.
- **Checks for who downloads them:**
  - `SHA256SUMS` holds the checksum of every package.
  - GitHub's attestation of provenance records which repository, workflow and tag built each one and the checksums. The notes show how to verify it with `gh attestation verify`, naming the release workflow and the tag: the repository alone would accept any of its workflows.
- **A draft, published by hand.** The workflow leaves the packages in a draft release that nobody sees until a person publishes it. Only that last job may write to the repository, and it reads nothing of it; only the one before it may ask GitHub for the attestation. Both run only for a tag.
- **Pull requests that change how packages are made** build them too, as artifacts of the run, and publish nothing.
- On Linux, the window's application id is `woop`, as the entry for the menu.

## Alternatives considered

- **Signing now.** It costs a certificate each year on Windows and a developer account on macOS; it can come later without changing any of this.
- **Publishing at once from the tag.** A mistake in a package would be public before anyone looked at it.
- **An MSI installer.** It needs another tool downloaded and checked in CI, for what the script already does.
- **Caching the build.** Faster, but what is published would depend on what an earlier run left.

## Consequences

- Windows warns the first time an unsigned Woop opens, and macOS refuses to open it until it is opened from its menu. The notes say how, and how to check the checksum first.
- The release workflow is a security control, like `ci.yml`: changing it is a security change.
- Packages need a person to try them before each release: the workflow only shows that they are made.
