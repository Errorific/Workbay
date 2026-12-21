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
`bay add` copied one into a bay. Bays therefore started on whatever commit a
library checkout last held, and keeping libraries current was left to other
tooling.

A library is normally a directory of checkouts maintained by tooling or by
hand, such as `~/src`. Its checkouts are not necessarily clean, checked out on
their default branch, or at the same commit as their remote. Refreshing them
must not disturb work in a checkout, and a bay added after an update should
start from a clean remote default branch rather than from local commits that
belong to the library.

## Options Considered

### Pull each checkout's current branch

- Pros
  - One obvious git command per project.
  - Updates whatever branch a person is working on.
- Cons
  - Switches nothing, so a checkout on a feature branch would update the wrong
    branch, and local commits would be merged or rebased into it.
  - A dirty or busy checkout makes `git pull` fail or require stashing.
  - Changing the checked-out branch's history is the wrong job for a library
    refresh.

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

Add `bay libraries update` to refresh the checkouts in the configured project
libraries. It fetches each project's `origin` and fast-forwards its local
default branch only when that can be done without switching branches or
disturbing unfinished work, other checkouts, ignored files, or diverged
commits. A project whose branch cannot move keeps the fetch and is reported
with the reason; failures are reported across the whole run and make the
command exit nonzero.

`bay add` by name keeps its copy behavior, but when `origin` has the default
branch, the copy starts its local default branch at the remote-tracking ref
instead of the source's local branch. Without that ref it falls back to the
source's local branch. This narrows the earlier add-by-name decision, which
copied the source's local default branch without consulting the remote-tracking
ref.

The command syntax, per-project update conditions, output, JSON fields, and
deferred extensions are specified in
[the bay design](../design/bays.md#bay-libraries-update---library-path).

## Consequences

- `bay libraries update` is the first command that writes to a project library.
  Other commands remain read-only toward libraries, and agents must not modify
  one by hand.
- Bays added after an update start at the fetched remote default whenever one
  exists, even if the library checkout is dirty, on another branch, ahead, or
  diverged. A library's unpushed commits no longer leak into a new bay's pull
  request, but they also do not travel with `bay add` unless fetched from the
  copy's `local` remote.
- A project that cannot be updated safely is left where it is after its fetch.
  The next update still sees its old local branch until someone resolves it,
  while the remote-tracking refs are current.
- Updating a project whose commits change a submodule pointer does not update
  the submodule. A subsequent `bay add` refuses the mismatched submodule as it
  does today; the library needs the submodule updated or checked out cleanly.
