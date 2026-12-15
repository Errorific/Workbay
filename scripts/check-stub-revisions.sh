#!/bin/sh
# Refuses a bundled skill stub whose text changed without its revision rising
# above every revision the commit is compared against, so a stub edited in one
# change cannot reuse the revision another change already used.
#
# Usage: scripts/check-stub-revisions.sh [--since REF] [--commit SHA]
#
#   --commit SHA  The commit whose stubs are checked. Defaults to HEAD.
#   --since REF   A ref the commit is compared against as well as the last
#                 release tag, such as origin/main. Optional.
#
# Rules, per stub in the commit:
#
# - The stub must record an integer revision.
# - A ref whose stub text is identical to the stub at the commit is not compared:
#   the stub did not change relative to that ref.
# - A ref that has no stub at that path is not compared: it predates the stub.
# - Otherwise the stub at that ref must also record an integer revision, and the
#   revision at the commit must be greater than it. A branch whose nearest release
#   is still v0.1.0 is told to rebase onto main, which records an integer revision.

set -eu

usage() {
	printf 'usage: scripts/check-stub-revisions.sh [--since REF] [--commit SHA]\n' >&2
}

since=''
commit=HEAD

while [ "$#" -gt 0 ]; do
	case "$1" in
	--since | --commit)
		if [ "$#" -lt 2 ]; then
			printf 'error: %s needs a value\n' "$1" >&2
			usage
			exit 2
		fi
		option="$1"
		value="$2"
		shift 2
		case "$option" in
		--since) since="$value" ;;
		--commit) commit="$value" ;;
		esac
		;;
	*)
		printf 'error: unexpected argument: %s\n' "$1" >&2
		usage
		exit 2
		;;
	esac
done

# Fails on a ref that is not a commit, so a typo cannot quietly skip every
# comparison by leaving no blob to find.
require_commit() {
	if git rev-parse --verify --quiet "$1^{commit}" >/dev/null; then
		return 0
	fi

	printf 'error: %s is not a ref; fetch it before running this check\n' "$1" >&2
	exit 1
}

require_commit "$commit"
if [ -n "$since" ]; then
	require_commit "$since"
fi

# The most recent release tag reachable from the commit. A clone without tags
# has nothing released to compare against, so the tag comparison is skipped.
tag="$(git describe --tags --abbrev=0 --match 'v*' "$commit" 2>/dev/null || true)"

# The blob a ref holds at a path, or nothing when the file is not there.
blob_at() {
	git rev-parse --verify --quiet "$1:$2" 2>/dev/null || true
}

# The revision recorded in a stub's frontmatter, as written. The value may be
# quoted or bare, because bay's frontmatter reader accepts both. Only an
# indented version inside the metadata block counts, and CRLF frontmatter is
# read the way bay reads it.
revision_field() {
	printf '%s\n' "$1" | awk '
		{
			line = $0
			sub(/\r$/, "", line)
		}
		NR == 1 {
			if (line != "---") exit
			next
		}
		line == "---" {
			closed = 1
			exit
		}
		{
			trimmed = line
			sub(/^[[:space:]]+/, "", trimmed)
			sub(/[[:space:]]+$/, "", trimmed)
			if (trimmed == "" || substr(trimmed, 1, 1) == "#") next

			indented = (line ~ /^[[:space:]]/)
			colon = index(trimmed, ":")
			if (colon == 0) exit
			key = substr(trimmed, 1, colon - 1)
			value = substr(trimmed, colon + 1)
			sub(/^[[:space:]]+/, "", value)
			sub(/[[:space:]]+$/, "", value)

			if (!indented) {
				in_metadata = (key == "metadata")
			}

			if (indented && in_metadata && key == "version") {
				if (value ~ /^".*"$/) {
					value = substr(value, 2, length(value) - 2)
				}
				revision = value
				found = 1
			}
		}
		END {
			if (closed && found) print revision
		}
	'
}

# True when a revision is a non-empty run of decimal digits.
is_integer() {
	case "${1:-}" in
	'' | *[!0-9]*) return 1 ;;
	*) return 0 ;;
	esac
}

# An integer revision in decimal, with leading zeros dropped so the shell does
# not read the number as octal.
decimal() {
	digits="$1"
	while [ "${digits#0}" != "$digits" ]; do
		digits="${digits#0}"
	done
	if [ -z "$digits" ]; then
		digits=0
	fi
	printf '%s' "$digits"
}

# The first release predates integer revisions, so a branch whose nearest
# release is still v0.1.0 has to be rebased onto main before it can be compared.
predates_integer_revisions() {
	[ "${1:-}" = "v0.1.0" ]
}

# Reports a stub at the commit whose revision is missing or is not an integer.
report_bad_commit_revision() {
	path="$1"
	value="$2"
	if [ -z "$value" ]; then
		printf '%s: metadata.version is missing; expected an integer revision\n' "$path" >&2
	else
		printf '%s: metadata.version is "%s", which is not an integer revision\n' "$path" "$value" >&2
	fi
	if predates_integer_revisions "$tag"; then
		printf 'The nearest release is %s, which predates integer revisions. Rebase onto main.\n' "$tag" >&2
	fi
}

# Reports a stub at a ref whose revision is missing or is not an integer.
report_bad_ref_revision() {
	path="$1"
	ref="$2"
	value="$3"
	if [ -z "$value" ]; then
		printf '%s: %s has no metadata.version; expected an integer revision\n' "$path" "$ref" >&2
	else
		printf '%s: %s records revision "%s", which is not an integer revision\n' "$path" "$ref" "$value" >&2
	fi
	if [ "$ref" = "$tag" ] && predates_integer_revisions "$ref"; then
		printf 'The nearest release is %s, which predates integer revisions. Rebase onto main.\n' "$ref" >&2
	fi
}

# Checks one stub in the commit, reporting it when its revision cannot be read
# or when it needs a revision it does not have. The ref that set the requirement
# is named, so the message says what to bump past.
check_stub() {
	path="$1"
	commit_blob="$(blob_at "$commit" "$path")"
	commit_value="$(revision_field "$(git show "$commit:$path")")"
	if ! is_integer "$commit_value"; then
		report_bad_commit_revision "$path" "$commit_value"
		return 1
	fi
	commit_revision="$(decimal "$commit_value")"

	required=-1
	required_from=''

	for ref in "$tag" "$since"; do
		if [ -z "$ref" ]; then
			continue
		fi

		ref_blob="$(blob_at "$ref" "$path")"
		if [ -z "$ref_blob" ] || [ "$ref_blob" = "$commit_blob" ]; then
			continue
		fi

		ref_value="$(revision_field "$(git show "$ref:$path" 2>/dev/null || true)")"
		if ! is_integer "$ref_value"; then
			report_bad_ref_revision "$path" "$ref" "$ref_value"
			return 1
		fi
		ref_revision="$(decimal "$ref_value")"
		if [ "$ref_revision" -gt "$required" ]; then
			required="$ref_revision"
			required_from="$ref"
		fi
	done

	# Nothing to compare against, so nothing to require.
	if [ "$required" -lt 0 ] || [ "$commit_revision" -gt "$required" ]; then
		return 0
	fi

	printf '%s: revision %s, but at least revision %s is needed, because %s records revision %s\n' \
		"$path" "$commit_revision" "$((required + 1))" "$required_from" "$required" >&2
	return 1
}

# Every stub in the commit. Guides carry no revision, so only stubs are checked.
stubs="$(git ls-tree -r --name-only "$commit" -- ':/skills' | grep -E '^skills/[^/]+/SKILL\.md$' || true)"

# The list is read in a subshell, because a pipeline is how a POSIX shell hands
# it to `read`, so the loop reports through its exit status instead of a
# variable. Every failing stub is reported before the check fails.
printf '%s\n' "$stubs" | {
	failed=0
	while IFS= read -r stub; do
		if [ -z "$stub" ]; then
			continue
		fi
		if ! check_stub "$stub"; then
			failed=1
		fi
	done
	if [ "$failed" -ne 0 ]; then
		printf 'A stub whose text changes bumps metadata.version past every revision already recorded. See AGENTS.md.\n' >&2
	fi
	exit "$failed"
}
