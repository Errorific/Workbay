---
title: Treat a branch as stored when a remote holds its commits or its content
date: 2026-11-30
status: accepted
references:
  - ../design/bays.md
  - 2026-11-25-add-projects-by-name-from-project-libraries.md
superseded_by: null
---

# Treat a branch as stored when a remote holds its commits or its content

## Context

A bay is closed by archiving it, so no work is deleted, but a branch created in
a bay exists only there until it is pushed. The check that decides whether
closing discards work therefore has to answer one question per branch: is this
branch's work stored somewhere else?

Everything is squash-merged, and the source branch is deleted when the merge
lands. A finished task's branch therefore has commits that no remote reference
holds, even though its work is on the default branch. That is the normal end
state of a task, so a check that counts only commits reports every completed bay
as unsafe.

The check runs inside `bay status`, which agents call repeatedly, and it decides
whether `bay close` refuses. It has to be fast, offline, and host agnostic,
because one bay can hold repositories from anywhere and a status call should not
depend on a network round trip or on credentials being present.

## Options Considered

### Commits on a remote only

- Pros: one local query, no ambiguity, no objects written, and nothing to
  explain.
- Cons: every squash merge reads as unstored. The bay refuses to close after
  every finished task, so the habit it teaches is `close --force`, which leaves
  the check worth less than the friction it adds.

### A merged merge request, looked up with `glab`

- Pros: authoritative for the squash case, and it matches the workflow that
  produced the state.
- Cons: needs the network and a token; it is GitLab-specific while a bay can
  hold a repository from any host; the merge is upstream, so the bay still has
  to fetch before the answer means anything; and it is a second source of truth
  next to the refs git already has.

### Content containment, by merging in memory

- Pros: local, offline, and host agnostic. It answers the question that matters
  rather than a proxy for it: would this branch change the default branch? It
  covers a squash merge, a plain merge, an ancestor, and a change that landed
  independently. Because it merges rather than diffs, it survives the target
  moving on after the merge.
- Cons: git writes the merged tree, so the check leaves unreferenced objects
  behind. It needs a remote default branch the bay has already fetched. A squash
  commit whose content differs from the branch tip reads as not stored. It needs
  git 2.38 for `--write-tree`.

## Decision

A branch counts as stored when either test passes:

1. `git rev-list <branch> --not --remotes` counts no commits, with the `local`
   remote left out when the project has another one, because `bay add` points
   `local` at a checkout on this machine rather than at a remote.
2. Merging the branch into the remote's default branch would change nothing.
   `git merge-tree --write-tree <target> <branch>` merges the two without
   touching the index, the working tree, or any reference, and a result equal to
   the target's own tree means the branch adds nothing to it.

Both the branch and the target are passed to git as full references. Git
prefers a tag over a branch when a short name matches both, so a branch named
`fix-retry` beside a tag of the same name would be judged by the tag's commits,
which is the direction that reports unstored work as stored.

The target is `refs/remotes/origin/HEAD` as the bay last fetched it, or the
remote-tracking head of the first remote that is not `local` when it has no
`origin`, falling back to `local` when it is the project's only remote.
Nothing fetches except the one `git fetch local` that `bay add` runs for a
project with no remote other than `local`, which also records the branch that
checkout's `HEAD` names so the containment test has a target. Nothing asks a
merge-request service.
Anything git cannot answer, including a conflict, a missing target, or a git too
old for `--write-tree`, counts as not stored. A detached `HEAD` is judged by the
first test alone.

That single fetch is what makes a project with only a `local` remote answerable:
the checkout `bay add` copied is a place the project's work exists, so its
branches are recorded as remote-tracking refs and the checks run against them.
Without it every branch would read as its whole history, which is the state the
one-fetch decision avoids. A project with no remote at all has nothing either
test could succeed against, so it is reported once for the project instead of
branch by branch, and `bay close` refuses until it is forced. A project whose
only remote is `local` is reported as clean when its checks pass, and `bay`
warns that nothing has been pushed anywhere. A project that also holds work of
its own is reported by that work instead, so the warning never claims storage
that a finding denies.

## Consequences

- A project whose only remote is the checkout it was copied from is judged
  against that checkout, so its work counts as stored there. Nothing about it is
  on a server, the checkout can be lost with the machine, and `bay` can only
  warn, which it does on status and on close while the project is clean.
- The one fetch `bay add` runs is local and adds no network access, but it means
  a copy with no other remote has references from the moment it exists, rather
  than starting empty and reporting its whole history.
- A merge that landed upstream since the bay's last fetch leaves its branch
  reported, so a finished bay can refuse to close until something fetches.
  `--force` is the escape, and an option to fetch before checking is the
  plausible next step.
- Each branch that is on no remote costs one in-memory merge per status call.
  The result is deterministic, so a repeat writes the same objects, and `git gc`
  collects them.
- A squash commit that differs from the branch tip, which happens when a
  conflict is resolved or a change is applied at merge time, reads as not
  stored. That follows from the rule: that exact content is not on the remote.
- `bay` needs git 2.38 or newer. Older git cannot answer the containment test,
  and the flags the scan passes to `git status` fail below 2.18, so on an old
  git every project is reported as uninspectable rather than degraded to a
  weaker answer. The floor is stated in the README so it is not a silent one.
- The check stays host agnostic, so a bay holding a GitHub repository behaves
  like one holding a GitLab repository, and no credential is needed to report a
  bay.
- `bay status` is no longer free of writes in the strict sense. It writes no
  reference, no tracked file, and no manifest, but git may refresh a project's
  index cache and the containment test writes objects.
