---
title: Add a Homebrew tap
date: 2026-12-04
status: accepted
references:
  - 2026-12-02-publish-release-binaries-on-github.md
  - ../development/releasing.md
superseded_by: null
---

# Add a Homebrew tap

## Context

[Publish release binaries on GitHub](2026-12-02-publish-release-binaries-on-github.md)
left a tap out of the first release, and recorded there that one could be added
later without changing that decision. Two things have since made the tap worth
its cost.

The archives are unsigned, and macOS does more than warn about a quarantined
unsigned binary: it kills it on launch. A browser download therefore produces a
`bay` that cannot run at all until the attribute is cleared, and the message
leading there is about malware rather than about a missing attribute. Homebrew
fetches with `curl`, which never applies the attribute, so a tap removes the
failure instead of documenting it.

Workbay is installed on more than one machine. Each hand install repeats the
same download, checksum, and `PATH` steps, and upgrading means repeating them
again. A tap reduces both to one command.

None of this changes the release: the same archives are what the tap and a
manual install both use.

## Options Considered

### Hand install from the archives only

- Pros: no second repository, and nothing that can drift from a release.
- Cons: every macOS user who downloads with a browser gets a binary that
  Gatekeeper refuses to run, and every upgrade is a manual repeat.

### A Homebrew tap in a separate repository

- Pros: one command to install and one to upgrade; Homebrew's fetch path avoids
  quarantine while still verifying the archive against a checksum; Homebrew can
  also provision the `git` that `bay status` requires.
- Cons: a second repository, and a formula that has to be bumped for every
  release or it silently serves the previous version. Each machine asks once
  whether to trust the tap, and there is no way to pre-answer it.

### Publish to crates.io

- Pros: `cargo install workbay` works, and later `cargo binstall`.
- Cons: still needs a Rust toolchain, which is what the archives exist to avoid.
  It reserves a crate name and adds a publish step per release without removing
  the need to bump anything.

### An install script fetched over `curl`

- Pros: one line to install, and nothing else to maintain.
- Cons: no checksum a user can inspect before running it, and piping a script
  into a shell is worse advice than downloading an archive that can be verified.

## Decision

`bay` is published through a Homebrew tap,
[`Errorific/homebrew-workbay`](https://github.com/Errorific/homebrew-workbay),
installed with `brew install Errorific/workbay/bay`. The formula installs the
published archives and builds nothing, so there is still one build of `bay` per
release rather than a second one.

The formula covers the targets the release publishes: Apple silicon macOS, and
x86_64 and aarch64 Linux. Intel macOS is refused rather than converted into a
build from source.

The formula depends on `git`, because `bay status` needs 2.38 or newer and stock
packages are older than that on several supported systems. Homebrew's git is
current by construction, which is a stronger guarantee than a version
requirement the formula cannot express and `brew audit` rejects.

Bumping the tap is automated by the workflow `brew tap-new` scaffolds, which
runs daily and opens a pull request. It needs no cross-repository credential
because it runs inside the tap repository with that repository's own token.

## Consequences

- Installing on macOS no longer produces a quarantined binary, so the `xattr`
  instruction survives only for someone who downloads an archive in a browser.
- `brew install bay` brings in Homebrew's `git` where a suitable one is missing.
  That is a heavier install than the archive alone, and it is the price of a
  guaranteed git rather than whatever the machine happens to have.
- A release is not finished when its draft is published. `brew install` serves
  the previous version until the bump pull request is merged, so each release
  has a second human step, and forgetting it leaves the tap quietly stale.
- The tap can break or lag independently of the release, and fixing a formula is
  a change to a second repository with its own history.
- Nothing is published to crates.io, so `cargo install --git` remains the route
  for Intel macOS and for Windows once it is supported.
