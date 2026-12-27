# Contributing to Workbay

## Getting Oriented

Start with these documents, each of which has a distinct responsibility:

- [README.md](README.md) is the user-facing project overview and entry point:
  what Workbay is, the problem it solves, and how to use it.
- [ARCHITECTURE.md](ARCHITECTURE.md) is a short, stable map of the system, its
  major responsibilities, invariants, and cross-cutting concerns. Code-map
  entries identify domain symbols rather than file paths. Volatile details
  belong in `docs/design/` or `docs/development/`.
- `CONTRIBUTING.md` (this file) explains how to work in the repository.
- [AGENTS.md](AGENTS.md) contains concise instructions for coding agents and
  links to the authoritative project documentation rather than duplicating it.
- [docs/README.md](docs/README.md) routes detailed documentation to the right
  directory and lists the rules for each.

## Repository Layout

| Location              | Purpose                                  |
|-----------------------|------------------------------------------|
| `README.md`           | Product overview                         |
| `ARCHITECTURE.md`     | High-level architecture                  |
| `CONTRIBUTING.md`     | Contributor guide                        |
| `AGENTS.md`           | Coding agent instructions                |
| `CHANGELOG.md`        | Notable changes, release by release      |
| `LICENSE`             | MIT license                              |
| `Cargo.toml`          | Package manifest and release profile     |
| `rust-toolchain.toml` | Pinned Rust toolchain and components     |
| `justfile`            | Project task recipes                     |
| `mise.toml`           | Pinned `just` and `tokei` versions       |
| `mise.lock`           | Locked tool downloads and checksums      |
| `src/lib.rs`          | Library holding all `bay` logic          |
| `src/main.rs`         | Thin entry point for the `bay` binary    |
| `skills/`             | Stubs for the bundled agent skills       |
| `assets/`             | Agent instructions and skill guides      |
| `tests/`              | Integration tests                        |
| `scripts/`            | Checks the gates run                     |
| `.github/workflows/`  | GitHub Actions CI and releases           |
| `.githooks/`          | Optional local git hooks                 |
| `renovate.json`       | Renovate dependency update configuration |
| `docs/`               | Extended documentation                   |
| `docs/decisions/`     | Architectural decision records           |
| `docs/research/`      | Research and investigations              |
| `docs/design/`        | Design specifications                    |
| `docs/development/`   | Development guides                       |
| `docs/user/`          | User documentation                       |

## Development Setup

### Prerequisites

- [rustup](https://rustup.rs/). The toolchain version and the `rustfmt` and
  `clippy` components are pinned in `rust-toolchain.toml`, and rustup installs
  them automatically the first time you run `cargo` in the repository.
- [mise](https://mise.jdx.dev/) to install the pinned tools (`just` and
  `tokei`). Run `mise install` once in the repository; with mise's shell
  integration enabled, `just` is then on your `PATH`. Without shell integration,
  run recipes from the repository root through `mise exec -- just`.
- `git`

### Common Tasks

```bash
just build                  # Debug build
just release                # Size-tuned release binary
just test                   # Run all tests
just size                   # Check Rust file code-line limits
just fmt                    # Format Rust sources
just fmt-check              # Check formatting
just lint                   # Formatting and Clippy checks
just check                  # Run lint, size, and tests
just stub-revisions         # Check skill stubs against origin/HEAD
```

`just --list` shows every recipe.

## Workflow

1. Create a branch from `main` for each change.
2. Commit in small, focused steps with messages that explain why the change is
   needed.
3. Make sure `just check` passes before opening a pull request on GitHub.
4. Update affected documentation in the same change as the code. When adding,
   renaming, moving, or removing a document under `docs/`, update the
   applicable subdirectory README index in the same change.
5. Record notable user-facing changes under `## [Unreleased]` in
   `CHANGELOG.md` in the same change. Refactors, tests, and documentation need
   no entry. Releasing is described in
   [docs/development/releasing.md](docs/development/releasing.md).
6. Record significant decisions as ADRs in `docs/decisions/`. ADRs may be
   revised during review but are substantively immutable after merge; see the
   [decisions README](docs/decisions/README.md).
7. Pull requests are squash-merged into `main`, so the pull request title and
   description become the commit message.

## Testing

- Every change ships with tests covering its behavior.
- Each installable skill has a stub at `skills/<name>/SKILL.md`, which is what
  `bay skills install` writes, and a guide at `assets/skills/<name>.md`, which is
  what `bay skills get` prints. A guide with no stub, such as `workbay-admin`,
  exists only at `assets/skills/<name>.md`, and its description lives in the skill
  bundle. The stub's `metadata.version` is a plain integer revision: bump it by
  one whenever the stub text changes, and leave it alone for revisions made
  while the change is under review. It exists only so a stub written by a newer
  `bay` is not overwritten by an older one. A change to a command or a flag
  edits the guide, not the stub.
- Tests exercise real `git` against repositories created in temporary
  directories. They never read or write a real project library, bay, or archive.
- The shell integration's tests run the integration `bay shell init` prints in a
  real `zsh`. A machine without one skips them and says so; CI installs `zsh` on
  Linux, and the absence of `zsh` there fails the test rather than skipping it.
- The safety check guards against data loss, so every condition it reports
  needs a test showing it is detected, and a test showing the safe case passes.
- Test output must be clean: no unexpected warnings or errors.
- Rust files are capped by code lines, not raw lines, so comments and blank
  lines do not count: 500 code lines for a production file under `src/` and
  1,000 for a test file. A test file is any `.rs` file under a `tests/`
  directory, including an extracted inline test module kept beside its module,
  or a file named `tests.rs`. `just size` runs `scripts/check-file-sizes.sh`,
  which reads tokei's counts and reports code, comment, blank, and total lines
  for every file over its limit.
- CI runs `just check` on Linux and macOS, in parallel on the same commit.
  macOS is the primary platform and the only platform where
  `#[cfg(target_os = "macos")]` code is compiled, so a change that passes on
  Linux alone can still break it.
