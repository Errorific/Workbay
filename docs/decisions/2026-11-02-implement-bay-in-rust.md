---
title: Implement bay in Rust
date: 2026-11-02
status: accepted
references:
  - 2026-12-02-publish-release-binaries-on-github.md
superseded_by: null
---

# Implement bay in Rust

## Context

`bay` needs to install as a single small binary that doesn't depend on a
language runtime or on any particular coding agent being installed. Agents also
call commands such as `bay status` repeatedly during a session, so startup time
adds up.

The work itself is mostly I/O: running `git` and other command-line tools,
parsing their porcelain output, and reading and writing the manifest. Execution
speed of the code itself is not a deciding factor.

The tools that will integrate with `bay`, such as coding agent extensions, are
written in TypeScript. Python was ruled out before the comparison below.

The same small CLI (subcommands, a `git status` call, and a JSON manifest read
and write) was built both ways and measured on macOS arm64:

| Build | Binary | Gzipped | Startup (hello world) |
|---|---|---|---|
| Bun 1.4 `--compile --minify` | 67.6 MB | 29.5 MB | ~127 ms |
| Rust release | 1.0 MB | 0.4 MB | ~10 ms |
| Rust size-tuned (`opt-level = "z"`, LTO, strip, `panic = "abort"`) | 0.5 MB | 0.2 MB | ~10 ms |

The Bun binary is almost entirely the embedded runtime, so it stays around
68 MB however much code `bay` has.

The initial `bay` scaffold (version 0.1.0, `clap` with derive, size-tuned
release profile) confirms the Rust figures: the binary is 403 KB (207 KB
gzipped), and `bay --version` has a median wall time of 7.9 ms over 200 runs on
macOS arm64, including process spawn.

## Options Considered

### TypeScript compiled to a single binary with Bun

- Pro: the same language as the tools that integrate with `bay`.
- Pro: cross-compiling to other platforms needs only a `--target` flag.
- Con: binaries of around 68 MB regardless of code size, and about 30 MB to
  download.
- Con: startup of over 100 ms on every invocation.

### Rust

- Pro: binaries of around 0.5 MB with the size-tuned release profile.
- Pro: startup of around 10 ms.
- Pro: no runtime to embed or install.
- Con: cross-compiling from macOS to Linux needs `cross` or `cargo-zigbuild`.

## Decision

Implement `bay` in Rust. Distribution is the deciding factor: a binary two
orders of magnitude smaller, with no embedded runtime and fast startup, suits a
tool that is called repeatedly by agents.

## Consequences

- Other tools integrate with `bay` through each command's `--json` output and
  the manifest, not by importing a library. This keeps the CLI output and the
  manifest as the contract, which is a cleaner boundary than shared code.
- Release builds for other platforms need either a cross-compilation tool or
  a separate build on each platform in CI.
- The size-tuned release profile is the default for release builds. Binary size
  should be watched when adding dependencies.
