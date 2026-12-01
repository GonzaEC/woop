# 0045. Check what CI downloads

- **Status:** Accepted
- **Date:** 2026-12-01

## Context

Actions are pinned to a full commit, so a moved tag cannot change them. The one that audits the dependencies, though, downloads `cargo-deny` from its release when it runs and does not check it. Releases can be changed after they are published, and these are not marked as immutable. A changed program could say that everything is right. In one run the download was not the program at all; it was noticed only because it could not be unpacked.

New versions of actions also waited less than those of crates, which wait a week before they are proposed.

## Decision

- **CI downloads `cargo-deny` itself** and runs it only if its SHA-256 is the one in the workflow. Anything else fails the job. Only the program is taken from the archive.
- **New versions of actions wait 7 days** before they are proposed, as crates do.

## Alternatives considered

- **Building `cargo-deny` from source** (`cargo install --locked`), whose crates are checked by their checksums. It takes minutes in each run, or a cache that would have to be trusted.
- **Keeping the action** and checking afterwards: what it downloads is inside its container.

## Consequences

- Nothing proposes new versions of `cargo-deny`: it is updated by hand, changing the version and the checksum together. The advisories it checks against are still fetched in each run.
- Dependabot raises no alerts for actions pinned to a commit, so a security fix of an action waits as well. An urgent one is updated by hand.
- The checksum says that the file is the one that was looked at, not that it is free of malice. It is compared with the one the project publishes and with the one GitHub shows.
