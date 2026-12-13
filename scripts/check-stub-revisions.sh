#!/bin/sh
# Refuses a bundled skill stub whose text changed without its revision rising
# above every revision the change is compared against, so a stub edited in one
# change cannot reuse the revision another change already used.
#
# Usage: scripts/check-stub-revisions.sh [base-ref]
#
# The base ref is what a change is compared against, such as origin/main. It is
# optional: without it only the last release tag is compared, so the check runs
# on a clone that has fetched nothing.
#
# Rules, per stub:
#
# - A ref whose stub text is identical to the stub at HEAD is not compared: the
#   stub did not change relative to that ref.
# - A ref that has no stub at that path is not compared: it predates the stub.
# - Otherwise the revision at HEAD must be greater than the revision at that
#   ref. A revision that is absent or is not an integer counts as 0, because the
#   stub scheme arrived after the first release, which recorded a date there.

set -eu

base="${1:-}"

if [ -n "$base" ] && ! git rev-parse --verify --quiet "${base}^{commit}" >/dev/null; then
	printf 'error: %s is not a ref; fetch it before running this check\n' "$base" >&2
	exit 1
fi

# The most recent release tag reachable from HEAD. A clone without tags has
# nothing released to compare against, so the tag comparison is skipped.
tag="$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)"

# The blob a ref holds at a path, or nothing when the file is not there.
blob_at() {
	git rev-parse --verify --quiet "$1:$2" 2>/dev/null || true
}

# The revision recorded in a stub's frontmatter, as written.
revision_field() {
	printf '%s\n' "$1" | awk '
		NR == 1 { if ($0 != "---") exit; next }
		$0 == "---" { exit }
		/^[[:space:]]*version:[[:space:]]*"/ {
			line = $0
			sub(/^[[:space:]]*version:[[:space:]]*"/, "", line)
			sub(/".*$/, "", line)
			print line
			exit
		}
	'
}

# A revision as a number. Anything that is not an integer counts as 0.
as_number() {
	case "${1:-}" in
	'' | *[!0-9]*) printf '0' ;;
	*) printf '%s' "$1" ;;
	esac
}

# The revision a stub carries at a ref.
revision_at() {
	as_number "$(revision_field "$(git show "$1:$2")")"
}

# Every stub in the tree. Guides carry no revision, so only stubs are checked.
stubs="$(git ls-tree -r --name-only HEAD -- ':/skills' | grep -E '^skills/[^/]+/SKILL\.md$' || true)"

status=0

for path in $stubs; do
	head_blob="$(blob_at HEAD "$path")"
	head_revision="$(revision_at HEAD "$path")"

	required=-1
	required_from=''

	for ref in "$tag" "$base"; do
		if [ -z "$ref" ]; then
			continue
		fi

		ref_blob="$(blob_at "$ref" "$path")"
		if [ -z "$ref_blob" ] || [ "$ref_blob" = "$head_blob" ]; then
			continue
		fi

		ref_revision="$(revision_at "$ref" "$path")"
		if [ "$ref_revision" -gt "$required" ]; then
			required="$ref_revision"
			required_from="$ref"
		fi
	done

	# Nothing to compare against, so nothing to require.
	if [ "$required" -lt 0 ] || [ "$head_revision" -gt "$required" ]; then
		continue
	fi

	printf '%s: revision %s, but at least revision %s is needed, because %s records revision %s\n' \
		"$path" "$head_revision" "$((required + 1))" "$required_from" "$required" >&2
	printf 'A stub whose text changes bumps metadata.version past every revision already recorded. See AGENTS.md.\n' >&2
	status=1
done

exit "$status"
