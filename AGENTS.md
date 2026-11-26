# AGENTS.md

Instructions for coding agents working on Workbay.

## Project Context

- [README.md](README.md) -- what Workbay is and the problem it solves
- [ARCHITECTURE.md](ARCHITECTURE.md) -- system overview and invariants
- [CONTRIBUTING.md](CONTRIBUTING.md) -- repository layout, setup, workflow, and
  testing expectations
- [docs/README.md](docs/README.md) -- where detailed documentation lives

Read `ARCHITECTURE.md` before changing how bays are created, populated, or
closed. Its invariants protect against losing work.

## Commands

Workbay is a Rust project with its toolchain pinned in `rust-toolchain.toml`.
Run these before considering a change complete:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Documentation Conventions

The repository's own documentation guidance is authoritative: this file,
`CONTRIBUTING.md`, `docs/README.md`, and the README in each `docs/`
subdirectory.

- Use `docs/README.md` to decide where a document belongs.
- When adding, renaming, moving, or removing a document under `docs/`, update
  the applicable subdirectory README index in the same change.
- ADRs in `docs/decisions/` may be revised before merge. After merge, change
  only non-substantive formatting and organizational metadata. Any change to
  recorded context, options, rationale, decision, or consequences needs a new
  ADR that supersedes the old one.
- Keep `ARCHITECTURE.md` short and stable. Put volatile details in
  `docs/design/` or `docs/development/`.
- Use `--` rather than Unicode em dashes, language identifiers on fenced code
  blocks, pipe tables, and relative links between documents.

## Code Conventions

- Format with `rustfmt` and keep `clippy` clean with warnings denied.
- Keep logic in the library (`src/lib.rs` and its modules). `src/main.rs` only
  parses arguments and hands off, so tests can call library code directly.
- Define the command line with `clap`'s derive API.
- Shell out to `git` rather than reimplementing git behavior, and parse its
  porcelain output.
- Treat each command's `--json` output and the manifest format as a public
  contract. Changing either is a breaking change.
- Update documentation in the same change as the behavior it describes.

## Testing

- Every change ships with tests.
- Use real `git` against repositories in temporary directories. Do not mock git.
- Tests must never touch a real project library, bay, or archive.
- CI runs on Linux only. When working on macOS, the local run of the commands
  above is the only macOS coverage, so never skip it before pushing.

## Safety

- Never write to a project library. Bays are populated by cloning or copying,
  never by working in one.
- `bay close` must archive, never delete, and must find repositories by
  scanning the disk rather than trusting the manifest.
- Treat a branch as safe to discard only when its commits are on a remote, or
  its tip matches the last commit of a merged pull request.

## Issue Tracking

There is no issue tracker.
