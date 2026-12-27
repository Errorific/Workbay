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
`just` and `tokei` are pinned in `mise.toml` and `mise.lock`. Run `just check`
from the repository root before considering a change complete. It runs
`just lint` (formatting and Clippy), `just size` (Rust file code-line limits),
and `just test`. `just --list` shows the other recipes.

If `just` is not already available, install the pinned version from the
repository with `mise install`, and run recipes through `mise exec -- just ...`
in non-interactive shells where mise's shell integration is not active. Because
mise selects its config from the current directory, run from the repository
root or pass the directory explicitly, such as `mise --cd <repo> install` and
`mise --cd <repo> exec -- just check`. A `just` provided by the dev environment
is fine; it does not have to come from mise.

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
- The skills in `skills/` are agent-facing stubs, and the guidance they point
  at is in `assets/skills/`. `skills/<name>/SKILL.md` is the stub `bay skills
  install` writes and `assets/skills/<name>.md` is the guide `bay skills get`
  prints. `workbay-admin` is guide-only: it has no stub under `skills/`, and its
  description lives in the bundled skill list in `src/agent.rs`. Change a
  command, flag, or behavior and the matching guide changes with it: update
  `assets/skills/workbay.md` when the command table or operating-bay guidance
  changes, `assets/skills/working-in-a-bay.md` when the change affects how an
  agent works in a bay, and `assets/skills/workbay-admin.md` when the change
  affects `bay config`, `bay skills` management, `bay shell init`, or `bay cd`.
  The stub's `metadata.version` is an integer revision, bumped by one
  whenever the stub text changes and left alone for revisions made while the
  change is under review. `scripts/check-stub-revisions.sh` enforces it, run as
  `--since origin/<base>` on every pull request and with `--commit <sha>` from
  the pre-push hook for each branch being pushed, and the gates are listed in
  [docs/development/releasing.md](docs/development/releasing.md).
- Use `--` rather than Unicode em dashes, language identifiers on fenced code
  blocks, pipe tables, and relative links between documents.
- Record notable user-facing changes under `## [Unreleased]` in `CHANGELOG.md`
  in the same change. The gates that refuse a release without a matching
  changelog section are in
  [docs/development/releasing.md](docs/development/releasing.md).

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
- CI runs the full checks above on Linux and macOS. Both still pass locally
  before pushing; a failure on either platform is a failure.

## Safety

- Never write to a project library by hand. `bay libraries update` is the only
  command that updates one, refreshing checkouts without switching branches;
  bays are populated by cloning or copying, never by working in a library.
- `bay close` must archive, never delete, and must find repositories by
  scanning the disk rather than trusting the manifest.
- Treat a branch as safe to discard only when its commits are on a remote, or
  its tip matches the last commit of a merged pull request.

## Issue Tracking

There is no issue tracker.
