# List available recipes.
default:
    @just --list

# Format Rust sources.
fmt:
    cargo fmt --all

# Check Rust formatting.
fmt-check:
    cargo fmt --all --check

# Lint all targets with Clippy, denying warnings.
clippy:
    cargo clippy --locked --all-targets -- -D warnings

# Run formatting and lint checks.
lint: fmt-check clippy

# Run the test suite.
test *args:
    cargo test --locked {{args}}

# Check Rust file code-line limits with tokei.
size:
    sh scripts/check-file-sizes.sh

# Build the debug binary.
build:
    cargo build --locked

# Build the size-tuned release binary.
release *args:
    cargo build --locked --release {{args}}

# Check bundled skill stubs against a base ref.
stub-revisions ref="origin/HEAD":
    sh scripts/check-stub-revisions.sh --since {{quote(ref)}}

# Run all quality gates.
check: lint size test
