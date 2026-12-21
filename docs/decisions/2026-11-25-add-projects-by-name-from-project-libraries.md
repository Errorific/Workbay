---
title: Add projects by name from project libraries
date: 2026-11-25
status: accepted
references:
  - 2026-11-13-store-user-configuration-in-xdg-toml.md
  - 2026-11-30-treat-a-branch-as-stored.md
  - 2026-12-09-install-shell-integration-as-a-wrapper.md
  - 2026-12-21-copy-added-projects-from-the-remote-default-branch.md
  - 2026-12-21-update-project-libraries-from-their-remotes.md
  - ../design/bays.md
  - ../design/configuration.md
superseded_by: null
---

# Add projects by name from project libraries

## Context

`bay add` clones a project from a remote URL. `project_library` is a list of
project libraries, each a local directory that holds project checkouts, and the
libraries in use are ordinary working areas such as `~/src`, which is what there
is today. Adding a checkout by name from a library is the fastest way to get a
real project into a bay. A library can equally be kept pristine by other
tooling; the same mechanism reads either.

What a bay costs is the deciding force. A working checkout is large: one of them
here is 1043 MB across 16,767 files with 61 tracked. `git clone` from a local
path hardlinks the object files, but it writes the working tree fresh, so every
bay pays the checkout's full size again. The filesystems in use support
copy-on-write, which shares file data instead of duplicating it.

Measured on that 1043 MB checkout, on APFS:

| Approach | Time | Disk consumed |
|---|---|---|
| `cp -Rc` of the whole checkout | 4.17s | 8 MB |
| `cp -Rc` of `.git` and the top-level entries holding tracked files | 0.18s | 1 MB |
| `git clone` from the local path | 0.10s | 0 MB, empty working tree |

Between those files, 16,585 are ignored build output and caches. They are 99% of
the file count and none of the reason to copy a checkout.

## Options Considered

### Clone from the local path

- Pros
  - Git moves refs only after objects are fully written, so a clone taken while
    another process updates the checkout is still consistent.
  - No new mechanism: `bay add` already does this for URLs.
  - Works on any filesystem.
- Cons
  - Writes the working tree, so each bay pays the checkout's full size.
  - Carries the source's branches, stashes and remote-tracking refs, which then
    look like the bay's own work to the safety check.
  - Hardlinks the object files, which a sandbox cannot distinguish from the
    library's copy if one is ever adopted.

### Hardlink clone

`git clone --local` with the default hardlinking.

- Pros
  - Free on disk and fast.
- Cons
  - The bay's object files are the source's files, so a write through the bay's
    path changes the source. Under a path-based sandbox that grants the bay and
    denies the library, this is a hole: the bay's path is writable and the
    library's file is the same inode.
  - Every bay carries the source's refs, so it inherits the same noise.

### Copy the whole checkout with copy-on-write

- Pros
  - Shares file data, so the bay costs almost nothing.
  - Brings ignored build output with it, so a project can be runnable
    immediately.
  - No hardlink to the source, so writes through the copy cannot reach it.
- Cons
  - Copies 16,767 files to delete most of them a moment later.
  - Brings another checkout's uncommitted, ignored and cached state into a bay
    that is meant to start clean.
  - A copy taken during a git operation has no consistency guarantee.

### Copy the tracked tree with copy-on-write

Copy `.git` and each top-level entry that holds a tracked file, then use git to
reach a clean tree.

- Pros
  - The same sharing at a fraction of the work: 0.18s and 182 files for the
    checkout that costs 4.17s and 16,767 files in full.
  - No ignored, cached or untracked state enters the bay.
  - One `cp` per top-level entry, so git's ignore rules are not reimplemented.
  - Submodules come along as plain directories, and their relative git
    directories still resolve, which a clone needs `--recurse-submodules` for.
- Cons
  - Nested ignored paths inside a tracked directory are copied and then removed.
  - Needs a second pass, switching and cleaning, before the tree is clean.

## Decision

`bay add <name>` resolves the name against the project libraries listed under
`project_library` in the user configuration, searched in the order written and
only one level deep. The first library holding a repository of that name wins.
Each entry is a table with a `path`, so a library can gain properties of its own
later without changing the shape of the setting.

A candidate counts as a project only when git agrees: `rev-parse
--show-toplevel` resolves to the candidate, `rev-parse --absolute-git-dir`
resolves to `<candidate>/.git`, and that is a real directory. This excludes a
worktree, whose git directory belongs to another checkout, a submodule, whose
git directory belongs to the enclosing repository, a bare repository, and any
directory that merely sits inside a checkout.

The copy is made with the filesystem's copy-on-write support, from `.git` and
the top-level entries that hold tracked files. It is then:

1. confirmed to be a repository of its own, so that no later step can reach an
   enclosing repository instead;
2. stripped of the source's worktree registrations, including those of
   submodules, which name checkouts outside the bay;
3. switched to the project's default branch, discarding tracked modifications,
   with hooks disabled so that the source's hooks cannot abort the copy, and
   without updating submodules, which the copied configuration could otherwise
   ask of the switch;
4. stripped of local branches other than that one, of any stash, and of the
   reflogs that would reference them;
5. cleaned of anything untracked left inside the copied entries, including
   inside submodules;
6. given a `local` remote pointing at the checkout it came from, while `origin`
   keeps whatever the source had;
7. checked for a clean tree before `bay add` reports success.

The default branch is `refs/remotes/origin/HEAD` when the branch it names exists
locally or on `origin`, then local `main`, then local `master`, and otherwise an
error. Nothing consults the remote, so this reads what the checkout already
knows and a stale record falls through to the fallbacks.

A source that is in the middle of an operation is refused: `index.lock`,
`shallow.lock`, `gc.pid`, `rebase-merge`, `rebase-apply`, `MERGE_HEAD`,
`CHERRY_PICK_HEAD`, `REVERT_HEAD`, or `BISECT_LOG`. So is a repository with no
commits, and one that keeps git state outside itself, which is any entry of its
git directory other than `hooks` being a link, because the copy would share it
with the source. All are checked before the destination exists, so a refusal
leaves nothing behind.

## Consequences

- A destination filesystem without copy-on-write degrades to a full copy. Both
  `cp -c` on macOS and `cp --reflink=auto` elsewhere fall back by themselves, so
  the add still succeeds, at the full cost, and nothing detects it.
- A library whose directories are read-only, as a pristine one may be, would
  produce a copy git cannot write into, and a failed add could not remove it.
  The copy assumes it can write to what it copies, so a read-only library has to
  be reconciled with that before it is configured.
- An untracked nested repository inside a tracked directory is refused rather
  than copied or deleted. `git clean` will not remove a nested repository, and
  deleting one would destroy a checkout the bay never had. A submodule at a
  different commit than the default branch records, or holding such a
  repository, is refused for the same reason.
- The source's hooks are copied but not run while the copy is made, so a hook
  that belongs to the source cannot abort the add. Once the project is in use
  they run as they would in any checkout.
- A source can keep git state outside itself without a link, and the copy
  inherits it: `--reference` or `--shared` leaves `objects/info/alternates`, a
  `commondir` file redirects the whole git directory, and an absolute
  `extensions.refStorage` payload puts the ref store elsewhere. None is
  detected: the link rule covers the top level of the git directory, and each
  of these is a value inside a file, so they are a known limitation rather than
  a refusal.
- The copy disables hooks, but it still runs the source's configuration:
  `switch` applies the copied `filter.<driver>.smudge`, so a configured filter
  can run during the add, and one that cannot run aborts it. Disabling filters
  would write pointer files into the copy instead.
- Worktrees are not project sources. Their git data belongs to another checkout,
  so a directory copy would leave the bay operating on the source's index.
- The copy's remote-tracking refs are the source's snapshot, not the remote's
  current state. Nothing fetches, so a bay can look up to date when it is not.
- A project starts clean. Uncommitted work in the source stays in the source,
  and the branch the source had checked out is dropped in favour of the default.
- A source without an `origin` remote is added with only the `local` remote, and
  `bay add` warns that the project has no remote to push to.
- The inherited branches are recoverable, because `local` points at the
  checkout they came from and `git fetch local` costs nothing on the same
  filesystem.
- No library is configured by default, so `bay add <name>` reports that none is
  configured rather than searching anything.
