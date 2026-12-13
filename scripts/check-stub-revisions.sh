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
# - A ref whose stub text is identical to the stub at the commit is not compared:
#   the stub did not change relative to that ref.
# - A ref that has no stub at that path is not compared: it predates the stub, or
#   the change removed it.
# - Otherwise the revision at the commit must be greater than the revision at
#   that ref. A revision that is absent or is not an integer counts as 0, because
#   the stub scheme arrived after the first release, which recorded a date there.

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
# quoted or bare, because bay's frontmatter reader accepts both.
revision_field() {
	printf '%s\n' "$1" | awk '
		NR == 1 { if ($0 != "---") exit; next }
		$0 == "---" { exit }
		/^[[:space:]]*version:[[:space:]]*/ {
			line = $0
			sub(/^[[:space:]]*version:[[:space:]]*/, "", line)
			sub(/[[:space:]]+$/, "", line)
			if (line ~ /^".*"$/) {
				line = substr(line, 2, length(line) - 2)
			}
			print line
			exit
		}
	'
}

# A revision as a plain decimal. Anything that is not an integer counts as 0,
# and leading zeros are dropped so the shell does not read the number as octal.
as_number() {
	digits="${1:-}"
	case "$digits" in
	'' | *[!0-9]*) printf '0' ;;
	*)
		while [ "${digits#0}" != "$digits" ]; do
			digits="${digits#0}"
		done
		if [ -z "$digits" ]; then
			digits=0
		fi
		printf '%s' "$digits"
		;;
	esac
}

# The revision a stub carries at a ref. A stub that is not there, or that has no
# readable revision, has none.
revision_at() {
	as_number "$(revision_field "$(git show "$1:$2" 2>/dev/null || true)")"
}

# Checks one stub in the commit, reporting it when it needs a revision it does
# not have. The ref that set the requirement is named, so the message says what
# to bump past.
check_stub() {
	path="$1"
	commit_blob="$(blob_at "$commit" "$path")"
	commit_revision="$(revision_at "$commit" "$path")"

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

		ref_revision="$(revision_at "$ref" "$path")"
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
