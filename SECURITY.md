# Security Policy

## Supported versions

Woop has no release yet: security fixes are made on `main`. Once it has, they are applied to the latest release only.

## Reporting a vulnerability

Please do not report security issues in public issues or discussions.

Use GitHub's [private vulnerability reporting](https://github.com/GonzaEC/woop/security/advisories/new) instead. Include a description of the issue, steps to reproduce and the affected platforms. You will receive an acknowledgement within a few days, and a fix or mitigation plan once the report has been assessed.

## How Woop protects you

Security is Woop's first priority ([ADR 0012](docs/adr/0012-security-tests-performance-priorities.md)). Among the measures in place:

- Output from programs is treated as untrusted ([ADR 0013](docs/adr/0013-bound-the-cost-of-program-output.md)):
  - programs cannot read or write the clipboard;
  - output waits in a bounded queue, so a program that floods the terminal slows itself down instead of exhausting memory or freezing the window;
  - input is written on a separate thread with a bounded backlog, and replies to terminal queries are limited, so a program that floods queries or stops reading cannot freeze the window or grow memory;
  - shell integration marks cost bounded work, whatever a program prints;
  - escape sequences that never end are cut off, and output can never be held back from the screen;
  - window titles are limited in length and stripped of control and invisible formatting characters.
- Pasted text keeps only printable characters, tabs and line breaks, so hidden control characters or escape sequences in copied text cannot act as keys. Woop shows and asks about pasted text that would run at once ([ADR 0049](docs/adr/0049-ask-before-a-paste-that-runs.md), [ADR 0050](docs/adr/0050-believe-the-paste-mode-only-from-who-set-it.md)).
- Programs are started by their full path, found only in absolute directories of `PATH`. On Windows they cannot be replaced while they start, and batch files run only with a path and arguments that `cmd.exe` reads as they are written ([ADR 0048](docs/adr/0048-allow-what-is-known-to-be-safe.md)).
- Command blocks come only from marks signed with the token of the session, which output and remote machines do not know ([ADR 0018](docs/adr/0018-per-session-mark-token.md)).
- The window waits a limited time for drives that do not answer ([ADR 0046](docs/adr/0046-nothing-waits-without-limit.md)).
- Property-based tests feed the terminal, the mark scanner and the input encoders arbitrary input on every CI run ([ADR 0014](docs/adr/0014-property-based-robustness-tests.md)).
- On Unix, the configuration, the shell history and the integration files count only if nobody else can change them or a directory above them ([ADR 0051](docs/adr/0051-close-the-security-list.md)).
- Woop's own code contains no `unsafe`; the compiler rejects it across the workspace.
- Every pull request, and a weekly scheduled run, checks all dependencies (direct and transitive) against the RustSec advisory database for vulnerabilities, unsound code, unmaintained crates and yanked versions, and checks their licences and sources, with the policy in [`deny.toml`](deny.toml). Accepted exceptions are listed there, each with its reason; today they all come from upstream crates that Woop cannot update on its own.
- Dependency and CI updates are proposed automatically after a one-week waiting period. Security fixes for dependencies are proposed as soon as GitHub's advisory database lists the issue and a compatible fixed version exists.
- CI runs with a read-only token and no secrets. Third-party CI actions are pinned to exact commits, and what CI downloads itself is checked against a checksum ([ADR 0045](docs/adr/0045-check-what-ci-downloads.md)); some actions still download tools of their own.
- Changes reach `main` only through pull requests that pass the required CI checks on Windows, macOS and Linux.
