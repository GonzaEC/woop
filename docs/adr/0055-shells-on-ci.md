# 0055. Install the shells CI does not have

- **Status:** Accepted
- **Date:** 2026-12-01

## Context

The end-to-end tests of a shell run only where it is installed. Ubuntu's runner comes with neither zsh nor fish, and the macOS one without fish: those tests were skipped, and a skipped test says `ok`.

## Decision

- **Ubuntu's job installs zsh and fish** from Ubuntu's own archive, as its first step: before the code of a pull request is fetched, so that none of it is there while something runs as the administrator.
- **`apt` checks the packages**: their index is signed by a key that comes with the runner, and holds the checksum of each. No other source or key is added.
- **On CI, a shell that should be there and is not fails its tests.** Only fish on macOS is excused.

## Alternatives considered

- **Fixed versions with their checksum**, as `cargo-deny` has ([ADR 0045](0045-check-what-ci-downloads.md)). The archive keeps one version of each, so every update would break CI. What is installed only runs tests, with a token that only reads and no secrets.
- **fish from a third-party archive, or on macOS from Homebrew**: one more to trust, for a shell that one system already covers.

## Consequences

- The job depends on Ubuntu's archive being reachable. The step gives up after three minutes.
- The versions of the shells change with the runner's, and a test can start to fail with no change here.
