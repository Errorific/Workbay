---
title: Update project libraries from their remotes
date: 2026-12-21
status: accepted
references:
  - 2026-11-25-add-projects-by-name-from-project-libraries.md
  - ../design/bays.md
  - ../design/configuration.md
superseded_by: null
---

# Update project libraries from their remotes

## Context

Project libraries are the local source `bay add <name>` copies projects from.
Until now `bay` only read them: `bay projects` listed their checkouts and
`bay add` copied one into a bay. Bays therefore started on whatever commit the
library checkout last held, and keeping libraries current was left to other
tooling.

A library is normally a directory of checkouts maintained by tooling or by
hand, such as `~/src`. Its checkouts are not necessarily clean, checked out on
their default branch, or even at the same commit as their remote. The update
must refresh them without disturbing work in a checkout, and a bay added after
an update should start from a clean remote default branch rather than from
local commits that belong to the library.

## Options Considered

### Pull each checkout's current branch

- Pros
  - One obvious git command per project.
  - Updates whatever branch a person is working on.
- Cons
  - Switches nothing, so a checkout on a feature branch would update the wrong
    branch, and local commits would be merged or rebased into it.
  - A dirty or busy checkout makes `git pull` fail or require stashing.
  - In a hand-managed working area, changing the checked-out branch's history is
    the wrong job for a library refresh.

### Fetch only

- Pros
  - Safe in every checkout state and needs no branch decision.
  - Gives `bay add` fresh remote-tracking refs to copy from.
- Cons
  - Leaves a pristine library's local default branch behind its remote.
  - A person looking at a library checkout sees a stale branch until they pull
    or switch themselves.

### Fetch always, fast-forward the default branch when safe, and copy from the remote default

- Pros
  - Fetching is always safe, so every project is reached even when its local
    branch cannot move.
  - A clean default branch, checked out or not, is brought up to date without
    switching branches or touching another checkout's work.
  - `bay add` copies the remote default when one is recorded, so a checkout
    left behind, ahead, or dirty still produces a clean bay at the fetched
    remote commit.
  - Local commits stay in the library and remain reachable through the copy's
    `local` remote.
- Cons
  - A project can be fetched without its local branch moving, which needs a
    clear report.
  - Copying from the remote default ignores local commits in the library; they
    are preserved in the source but do not appear in a new bay.
  - Fast-forwarding a superproject with a changed submodule pointer leaves the
    submodule at its old checkout unless it is updated separately.

## Decision

Add `bay libraries update [--library <path>] [--json]`. The command name is
plural because the default run covers every configured library. `--library`
takes a configured library path, may be repeated, matches after expanding a
leading `~`, and refuses a path that is not configured. Library entries still
have only `path`; naming them is deferred.

The command discovers projects the way `bay projects` does, ordered by name and
library order, including shadowed checkouts and skipping missing libraries. It
processes them sequentially for now. For each project:

1. A project with no `origin` remote is skipped and reported.
2. Fetch `origin` unconditionally, with hooks and submodule recursion off. A
   fetch failure is reported as a failure and the run continues.
3. Resolve the default branch the way `bay add` does. If `origin` has no such
   branch, the fetch stands and the project is reported as fetched only.
4. If the local default branch already matches `origin`, report it up to date.
5. If the local default branch is ahead of or diverged from `origin`, report
   that and leave it unchanged.
6. If the local default branch is behind, fast-forward it when the checkout is
   not busy. When another branch is checked out, or `HEAD` is detached, move
   the local ref only, unless another worktree has that branch checked out.
   When the default branch itself is checked out, require no changes or
   untracked files, then fast-forward the working tree too. If Git refuses
   because the fast-forward would overwrite an ignored or untracked file, keep
   the fetch and report it as fetched only.
7. Fast-forwards run with hooks disabled, submodule recursion off, autostash
   off, and do not overwrite ignored or untracked files. The update never
   switches branches, stashes, cleans, or rebases.

Each project reports one of `updated`, `up_to_date`, `fetched`, `skipped`, or
`failed`, with the branch and a reason when one applies. The human output is
one line per project followed by a summary; `--json` reports a `projects` array
with `name`, `path`, `branch`, `status`, and `reason` fields. Fetch and update
failures make the command exit nonzero after the full report is printed;
behind, fetched-only, and skipped results do not.

`bay add` by name keeps its copy behavior, but when `origin` has the default
branch, the copy's local default branch starts at `refs/remotes/origin/<branch>`
instead of the source's local branch. Without an `origin` ref it keeps using
the source's local branch. The source checkout is never modified by the copy,
and the copy's `local` remote still lets a dropped local branch be fetched
deliberately. This narrows the earlier add-by-name decision, which copied the
source's local default branch snapshot without consulting the remote-tracking
ref.

## Consequences

- `bay libraries update` is the first command that writes to a project library.
  Other commands remain read-only toward libraries, and agents must not modify
  one by hand.
- Bays added after an update start at the fetched remote default whenever one
  exists, even if the library checkout is dirty, on another branch, ahead, or
  diverged. A library's unpushed commits no longer leak into a new bay's pull
  request, but they also do not travel with `bay add` unless fetched from the
  copy's `local` remote.
- A checkout that is busy, or a local default branch that is dirty, ahead,
  diverged, held in another worktree, or whose fast-forward would overwrite
  ignored or untracked files, is left where it is after its fetch, so the next
  update still sees the old local branch until someone resolves it.
- Updating a project whose commits change a submodule pointer does not update
  the submodule. A subsequent `bay add` refuses the mismatched submodule as it
  does today; the library needs the submodule updated or checked out cleanly.
- Updates run one project at a time. Parallelising them and running configured
  follow-up commands for updated projects are deferred; the per-project result
  shape leaves room for both.
