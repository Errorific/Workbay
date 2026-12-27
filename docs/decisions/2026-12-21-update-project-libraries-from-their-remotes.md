---
title: Update project libraries from their remotes
date: 2026-12-21
status: accepted
references:
  - 2026-11-25-add-projects-by-name-from-project-libraries.md
  - 2026-12-21-copy-added-projects-from-the-remote-default-branch.md
  - 2026-12-27-update-project-libraries-in-parallel-with-a-failure-threshold.md
  - ../design/bays.md
superseded_by: null
---

# Update project libraries from their remotes

## Context

Project libraries are local directories of checkouts that `bay add` copies and
`bay projects` lists. `bay` has only read them, leaving it to people or other
tooling to keep their remote-tracking refs current. A library checkout is not
necessarily clean, checked out on its default branch, or at the same commit as
its remote. Refreshing a library must make progress without disturbing work in
any of its checkouts.

How a bay starts from refreshed remote refs is a separate decision; see
[Copy added projects from the remote default branch](2026-12-21-copy-added-projects-from-the-remote-default-branch.md).

## Options Considered

### Pull each checkout's current branch

- Pros
  - One obvious git command per project.
  - Updates whatever branch a person is working on.
- Cons
  - Switches nothing, so a checkout on a feature branch updates the wrong
    branch, and local commits can be merged or rebased into it.
  - A dirty or busy checkout makes `git pull` fail or require stashing.
  - Changing the checked-out branch's history is the wrong job for a library
    refresh.

### Fetch only

- Pros
  - Safe in every checkout state and needs no branch decision.
  - Refreshes the remote-tracking refs for every project.
- Cons
  - Leaves a pristine library's local default branch behind its remote.
  - A person looking at a library checkout sees a stale branch until they pull
    or switch themselves.

### Fetch always, then fast-forward the default branch when safe

- Pros
  - Fetching is always safe, so every project is reached even when its local
    branch cannot move.
  - A clean default branch can be brought up to date without switching
    branches, whether it is checked out in the main checkout or not checked out,
    unless another worktree holds it.
  - Local commits stay in the library and remain reachable through each copy's
    `local` remote.
- Cons
  - A project can be fetched without its default branch moving, which needs a
    clear report.
  - Fast-forwarding a superproject with a changed submodule pointer leaves the
    submodule at its old checkout unless it is updated separately.
  - More checkout states must be recognised before a branch is safe to move.

## Decision

Add `bay libraries update` to refresh the checkouts in the configured project
libraries. It fetches each project's `origin`, then fast-forwards the local
default branch only when that can be done without disturbing the checkout.
Updates leave the local default branch where it is after the fetch when the
project is busy, the default branch is checked out with changes or untracked
files, the default branch is ahead of or diverged from its remote or checked
out in another worktree, or the fast-forward would overwrite ignored or
untracked files.

Updates never switch branches, stash, clean, rebase, or update submodules. A
project without `origin` is skipped, and a fetch or update failure is reported
along with all other projects before the command exits nonzero. Fetched-only,
up-to-date, and skipped results are reported but do not fail the run. The
command syntax, per-project conditions, statuses, output, and JSON fields are
specified in
[the bay design](../design/bays.md#bay-libraries-update---library-path---threads-n---continue-on-failure).

## Consequences

- `bay libraries update` is the first command that writes to a project library.
  Other commands remain read-only toward libraries, and agents must not modify
  one by hand.
- Remote-tracking refs are refreshed for every project whose fetch succeeds,
  even when its local default branch cannot move. A local default branch that
  cannot be safely fast-forwarded stays where it is until someone resolves it,
  while the next update still fetches first.
- Local work in a library checkout is not disturbed: branches are not switched,
  changes are not stashed or discarded, and submodules are not updated. A
  changed submodule pointer leaves the submodule at its old checkout, and a
  subsequent `bay add` refuses the mismatch as it does today.
- One failing project does not stop the rest of the run. Every project is
  reported, followed by a nonzero exit if any fetch or update failed.
