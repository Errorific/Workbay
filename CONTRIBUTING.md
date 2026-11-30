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
| `LICENSE`             | MIT license                              |
| `Cargo.toml`          | Package manifest and release profile     |
| `rust-toolchain.toml` | Pinned Rust toolchain and components     |
| `src/lib.rs`          | Library holding all `bay` logic          |
| `src/main.rs`         | Thin entry point for the `bay` binary    |
| `skills/`             | Agent skills bundled into the binary     |
| `assets/`             | Agent instruction text seeded into a bay |
| `tests/`              | Integration tests                        |
| `.github/workflows/`  | GitHub Actions CI                        |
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
- `git`

### Common Tasks

```bash
cargo build                                  # Debug build
cargo test                                   # Run all tests
cargo fmt --check                            # Check formatting
cargo clippy --all-targets -- -D warnings    # Lint, treating warnings as errors
cargo build --release                        # Size-tuned release binary
```

## Workflow

1. Create a branch from `main` for each change.
2. Commit in small, focused steps with messages that explain why the change is
   needed.
3. Make sure formatting, lints, and tests pass before opening a pull request
   on GitHub.
4. Update affected documentation in the same change as the code. When adding,
   renaming, moving, or removing a document under `docs/`, update the
   applicable subdirectory README index in the same change.
5. Record significant decisions as ADRs in `docs/decisions/`. ADRs may be
   revised during review but are substantively immutable after merge; see the
   [decisions README](docs/decisions/README.md).
6. Pull requests are squash-merged into `main`, so the pull request title and
   description become the commit message.

## Testing

- Every change ships with tests covering its behavior.
- The bundled skill's frontmatter records the skill's own version, independent
  of `Cargo.toml`. A test fails when that version is not numeric. Bump it only
  when the skill changes.
- Tests exercise real `git` against repositories created in temporary
  directories. They never read or write a real project library, bay, or archive.
- The safety check guards against data loss, so every condition it reports
  needs a test showing it is detected, and a test showing the safe case passes.
- Test output must be clean: no unexpected warnings or errors.
- CI runs formatting, lints, and tests on Linux only, because macOS runners
  cost about ten times as much while the repository is private. macOS is the
  primary platform, so run the full checks locally on macOS before pushing;
  that local run is the only macOS coverage a change gets.
