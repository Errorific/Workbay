# Releasing Workbay

How a version of `bay` becomes a GitHub release. The changelog rules are in
[CONTRIBUTING.md](../../CONTRIBUTING.md); this is the mechanics.

## What a release has to agree on

| Where | Holds |
|---|---|
| `Cargo.toml` | The version `bay --version` reports |
| `CHANGELOG.md` | A `## [<version>] - <date>` section describing it |
| The tag | `v<version>` |

All three are checked before anything is built, so a mismatch fails the release
rather than publishing something mislabelled.

## Cutting a release

1. Bump `version` in `Cargo.toml`, then run `cargo build` so `Cargo.lock`
   follows. (`--locked` fails here, because the lock still names the old
   version.) This is the only place a release version is written; the binary
   reports it through `clap`.
2. In `CHANGELOG.md`, rename `## [Unreleased]` to `## [<version>] - <date>`,
   add a new empty `## [Unreleased]` above it, and add the `[unreleased]` and
   `[<version>]` comparison links at the bottom.
3. Commit both, open a pull request, and merge it. `cargo test` fails while the
   version and the changelog section disagree, so the pull request fails until
   both agree.
4. Tag the merged commit on `main` and push the tag:

   ```console
   $ git switch main && git pull
   $ git tag --annotate v0.1.0 --message "Workbay 0.1.0"
   $ git push origin v0.1.0
   ```

5. The [release workflow](../../.github/workflows/release.yml) verifies the tag,
   tests and builds each target, and creates a **draft** release with the
   archives, `SHA256SUMS`, and release notes taken from the changelog section.
6. Check the draft, then publish it:

   ```console
   $ gh release edit v0.1.0 --draft=false
   ```

Publishing is a separate step on purpose while the release process is new: the
artifacts and notes can be inspected before anyone can download them.

## Bumping the tap

The [Homebrew tap](https://github.com/Errorific/homebrew-workbay) pins a `url`
and `sha256` for each platform, so it serves the previous version until those
are bumped. Those three pairs are what `brew bump` cannot update: it rewrites
only the top-level `url` and then reads the version back from the `on_linux`
block it left alone. The tap's [Bump
formula](https://github.com/Errorific/homebrew-workbay/blob/main/.github/workflows/bump.yml)
workflow runs daily instead, rewrites every pair from the archives the release
published, and opens a pull request with the change. It also runs when its own
workflow or script changes, and on a pull request that touches them, where it
rewrites the formula without committing so the change is exercised before it
merges.

To start it immediately rather than wait for the schedule, dispatch it:

```console
$ gh workflow run bump.yml --repo Errorific/homebrew-workbay
```

Dispatching needs a token with the `workflow` scope, which is not part of the
`repo` scope used for everything else here. The workflow opens the pull request
with `GITHUB_TOKEN`, so the tap has to allow Actions to create pull requests in
its own settings; without it the run pushes its branch and then fails at the
pull request, which the next run replaces and retries. Merge the pull request
once its checks pass, then `brew update && brew upgrade bay` offers the new
version. A release that nobody bumps stays out of the tap, which is the one thing
about a release that is not finished when the draft is published.

## Gates

GitHub cannot validate a tag as it is created. Tag protection rules can restrict
who creates `v*` tags, but not what the tag contains, so every content check has
to run after the tag exists. There are four, in the order they run:

| Gate | Runs | Catches |
|---|---|---|
| [`tests/changelog.rs`](../../tests/changelog.rs) | Every `cargo test`, including CI on each pull request | A `Cargo.toml` version with no dated changelog section |
| [`scripts/check-stub-revisions.sh`](../../scripts/check-stub-revisions.sh), as the `stub-revisions` job in `ci.yml` | Every pull request, against the base branch | A bundled skill stub whose text changed without its revision rising |
| `verify` job in `release.yml` | Tag push, before any build | Tag not matching `Cargo.toml`, no changelog section for the tag, tag not on `main` |
| [`.githooks/pre-push`](../../.githooks/pre-push) | Commit or tag push, locally | A `v*` tag without a changelog section, and a stub whose revision did not rise in a commit being pushed, before they leave the machine |

The first gate is the one that matters: it fails on the release pull request,
before a tag exists at all. The `verify` job is the backstop for a tag pushed
from a clone with the hook disabled, or with `git push --no-verify`.

The hook is the only check that can run before the tag reaches GitHub. It is
not installed automatically, because git does not version hook installation:

```console
$ git config core.hooksPath .githooks
```

### The stub revision gate

A bundled skill stub records a revision, and a revision means one text: an older
`bay` must not replace a stub a newer one wrote. The gate refuses a change that
edits `skills/<name>/SKILL.md` without raising `metadata.version` above every
revision it can compare against, which is what stops two changes from claiming
the same next revision and the second one to merge from silently winning, as
long as the ref it is compared against is current.

The script takes the commit to check and the ref to compare it against:

```console
$ scripts/check-stub-revisions.sh --since origin/main --commit HEAD
```

`--commit` defaults to `HEAD` and names the commit whose stubs are read, which
is what the hook uses: it runs the check once per pushed branch at the commit
being pushed, so the check describes the push rather than the checkout. `--since`
is optional; without it only the release tag is compared, which is why the hook
needs nothing fetched.

It compares each stub against two refs: the last release tag reachable from the
commit, as `git describe --tags --abbrev=0 --match 'v*'` reports it, and the
`--since` ref when one is given. A ref whose stub text is identical to the one at
the commit is not compared at all, so a change that does not edit a stub needs no
bump against that ref, and a ref that has no stub at that path is not compared
either, so a stub added after the last release needs no bump against it. The stub
at the commit must still record an integer revision either way. A stub the change
removes is not checked at all: the stub list is read from the commit being
checked, so a path that survives only in the ref is never reached.

The stub at the commit under check, and a stub at a ref it is compared against,
must record an integer revision. A missing or non-integer value fails the check,
naming the stub and the value it found, and the ref when one is involved. The
first release, `v0.1.0`, recorded a date such as `2026.12.02`, so a branch whose
nearest release is still `v0.1.0` fails and is told to rebase onto `main`, which
records an integer revision.

The comparison against the base branch is only as current as that branch. A
branch that is behind `main` is compared against what `main` held when it was
last updated, so it can pass a revision `main` has since taken; update the
branch before relying on the check, or make the job a required status check and
keep the branch protection setting that requires branches to be up to date
before merging.

## Targets

| Archive | Built on | Notes |
|---|---|---|
| `bay-<version>-x86_64-unknown-linux-musl.tar.gz` | `ubuntu-latest` | Static, so it does not depend on the distribution's glibc |
| `bay-<version>-aarch64-unknown-linux-musl.tar.gz` | `ubuntu-24.04-arm` | Static |
| `bay-<version>-aarch64-apple-darwin.tar.gz` | `macos-15` | Apple silicon only; Intel macOS is not built |

Each archive holds the `bay` binary and `LICENSE`. `SHA256SUMS` covers all
three. The binary bundles every agent skill guide and stub, so the archive is
the whole install. The Homebrew formula installs these same archives rather than
building anything, so a target that is not published here is not available
through the tap either.

Each build job creates a build provenance attestation for the binary it
packages. Anyone can confirm the binary came from this repository's release
workflow by verifying it with `gh attestation verify`, pinning the signer with
`--signer-workflow Errorific/Workbay/.github/workflows/release.yml` alongside
`--repo Errorific/Workbay`.

Each target is compiled and its tests are run on a runner of the same
architecture, so no archive is packaged without its tests having passed on that
architecture. The Linux runners install `zsh` first, because the shell
integration tests run the emitted integration in a real zsh and refuse to skip
on CI. The musl targets need no external toolchain beyond `rustup target add`.

## Recovering from a bad tag

- Nothing published yet. If a draft release exists, `gh release delete v0.1.0
  --cleanup-tag` removes the draft, its assets, and the tag; run
  `git tag --delete v0.1.0` if the local tag survives. If the workflow failed
  before the release job ran, there is no release for that command to find and
  it fails, so delete the tags directly: `git push --delete origin v0.1.0` and
  `git tag --delete v0.1.0`. Fix `main`, then tag again.
- Published: do not rewrite the tag. Release the fix as the next patch version,
  and mark the broken section `[YANKED]` in the changelog the way Keep a
  Changelog describes.

Re-running the workflow for a tag that already has a draft replaces its assets
and regenerates its notes from the changelog, so a failed job can be retried
without cleanup and the notes cannot drift from the changelog. Editing the draft
notes by hand is pointless for the same reason. A published release is refused
instead: its archives and `SHA256SUMS` are what users already downloaded, so a
correction is a new version.

## Known limits

- The archives are not signed or notarised. macOS quarantines a file downloaded
  by a browser and then refuses to run the unsigned `bay`; `xattr -d
  com.apple.quarantine bay` clears it. A `curl` download never sets the
  attribute, and neither does Homebrew, so the tap and the `curl` recipe in the
  README avoid it entirely.
  Signing needs an Apple Developer account and is not set up.
- Nothing is published to crates.io, so there is no `cargo install workbay`.
  Installing from source uses `cargo install --git`.
