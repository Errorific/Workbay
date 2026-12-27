#!/bin/sh
# Refuses production Rust files over 500 code lines and test files over 1,000.
#
# Code lines are what tokei reports as `code`, so comments and blank lines do
# not count against a file. A test file is any Rust file under a directory
# named tests, including an extracted test module kept beside the module it
# tests, or a file named tests.rs. Every other Rust source file is production.

set -eu

cd "$(dirname "$0")/.."

production_limit=500
test_limit=1000

raw="$(mktemp)"
trap 'rm -f "$raw"' EXIT

tokei --streaming simple --types Rust src tests >"$raw"

report="$(
	awk -v production_limit="$production_limit" -v test_limit="$test_limit" '
		NR <= 2 { next }
		$1 == "Rust" {
			path = $2
			lines = $3
			code = $4
			comments = $5
			blanks = $6
			is_test = (path ~ /(^|\/)tests(\/|\.rs$)/)
			limit = is_test ? test_limit : production_limit
			if (code > limit) {
				printf "error: %s has %d code lines, over the %d-line limit (%d total: %d comments, %d blanks)\n", path, code, limit, lines, comments, blanks
			}
		}
	' "$raw" | sort
)"

if [ -n "$report" ]; then
	printf '%s\n' "$report" >&2
	count="$(printf '%s\n' "$report" | wc -l | tr -d ' ')"
	printf 'error: %s files exceed the code-line limits\n' "$count" >&2
	exit 1
fi
