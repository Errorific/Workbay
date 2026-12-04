---
title: Publish release binaries on GitHub
date: 2026-12-02
status: accepted
references:
  - 2026-11-02-implement-bay-in-rust.md
  - 2026-11-30-ship-agent-guidance-with-the-binary.md
  - 2026-12-04-add-a-homebrew-tap.md
  - ../development/releasing.md
superseded_by: null
---

# Publish release binaries on GitHub

## Context

`bay` is one small binary with no runtime dependency beyond `git` 2.38, and both
agent skills are compiled into it, so a binary is a complete install. The first
release therefore needs a way for someone to get that binary onto a developer
machine without a Rust toolchain and without cloning the repository.

The platforms in scope are the ones `bay` is used on: Linux and macOS. Windows
is not a candidate yet, because `src/library.rs` uses
`std::os::unix::ffi::OsStrExt` unconditionally and does not compile there, and
macOS is the primary development platform.

Two properties of the software shape the choice. Linux distributions disagree
about glibc, which is why a binary linked against a recent one refuses to start
on older systems, and macOS has two architectures with no guarantee that a user
is on either. There is also no code signing identity, so whatever is published
is unsigned.

## Options Considered

### Source only, installed with `cargo install`

- Pros: nothing to build, host, or verify; `Cargo.toml` stays the only place a
  version is written; no target matrix to keep working.
- Cons: every user needs a Rust toolchain and a compile, which is a poor
  first-run experience for a command line tool; it establishes nothing about
  whether a released artifact works; and the crate is not on crates.io, so even
  this route needs the repository.

### GitHub Releases, dynamically linked against the runner's glibc

- Pros: the smallest matrix, since the default Linux and macOS runners can both
  build and test their own target.
- Cons: the Linux binary requires whatever glibc the runner image carries, so it
  fails on any older distribution. Building on an older image only moves the
  boundary and creates a maintenance task of its own.

### GitHub Releases, static musl Linux and Apple silicon macOS

- Pros: a static binary has no glibc floor and runs on any Linux with `git`. Each
  target is compiled and its tests run on a runner of the same architecture, so
  nothing is packaged untested. It needs no tooling beyond `rustup target add`
  and the runners GitHub already hosts for public repositories.
- Cons: the musl targets are tier 2 rather than tier 1. A static binary cannot
  use the system's name service switch, which does not matter here because
  nothing in `bay` resolves names itself and `git` does. Intel macOS users are
  left without an artifact, and unsigned archives trip macOS Gatekeeper.

### `cargo-dist`, or a Homebrew tap

- Pros: installers and a friendlier install than a tarball.
- Cons: `cargo-dist` generates and then owns a release workflow much larger than
  the build it wraps. A tap is a second repository to maintain. Neither removes
  the need for the target matrix, so both are additions rather than substitutes.

## Decision

A `v<version>` tag on `main` publishes three archives through GitHub Releases:
`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, and
`aarch64-apple-darwin`. The Linux binaries are statically linked, Intel macOS and
Windows are not built, and nothing is published to crates.io.

The tag must equal the `Cargo.toml` version, must have a matching dated section
in `CHANGELOG.md`, and must be on `main`. The release is created as a draft, and
publishing it is a separate manual step. The release notes are the changelog
section rather than a second place to write them.

## Consequences

- Installing on Linux needs nothing but `git`, whatever the distribution and
  however old its glibc.
- The musl targets are supported but less travelled than glibc ones, so a
  linking failure is possible and would surface at the first tag rather than
  during normal development.
- Unsigned archives downloaded by a browser are quarantined by macOS, and the
  user must clear the attribute or download with `curl`. Notarising them needs an
  Apple Developer account, which this decision does not provide.
- Users on Intel macOS, and on Windows, must build from source. Adding either is
  additive and needs only a target whose tests run on a matching runner, but
  Windows also needs the Unix-only code paths addressed first.
- The arm64 Linux artifact depends on GitHub continuing to host arm64 runners for
  public repositories. Without one, that target has nowhere to build.
- Nothing is published to crates.io, so `cargo install workbay` does not work and
  the crate name stays unreserved. A tap or a crates.io release can be added
  later without changing this decision.
- A published release is refused rather than replaced by a re-run, so correcting
  a bad release means publishing a new version and marking the old one yanked.
