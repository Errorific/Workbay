---
title: Copy added projects from the remote default branch
date: 2026-12-21
status: accepted
references:
  - 2026-11-25-add-projects-by-name-from-project-libraries.md
  - 2026-12-21-update-project-libraries-from-their-remotes.md
  - ../design/bays.md
superseded_by: null
---

# Copy added projects from the remote default branch

## Context

`bay add <name>` copies a project checkout from a configured project library.
The copy has to start the bay's local default branch somewhere. The library
checkout's local default branch is whatever the person or tooling there last
left it on, but that checkout can be ahead of, behind, or diverged from its
remote, or have uncommitted work. Its local commits belong to the library;
starting a bay from them would fold that work into the bay and any pull request
opened from it.

The source checkout already holds remote-tracking refs from its last fetch.
Choosing which of those refs to copy is independent of how they are refreshed;
the refresh command is a separate decision.

## Options Considered

### Copy the source's local default branch

- Pros
  - Brings unpushed library commits into a new bay.
  - Works without a remote or any fetched remote-tracking ref.
  - Preserves the original add-by-name behavior exactly.
- Cons
  - Unpushed commits in the library leak into the new bay's history and any
    pull request opened from it.
  - A library checkout left ahead, diverged, or holding unrelated work starts
    the bay somewhere other than the remote default.
  - The source checkout's dirty state or checked-out branch makes the starting
    point surprising.

### Prefer the remote-tracking default branch when available

- Pros
  - The bay starts at the remote's default branch as last fetched, regardless
    of the library's local branch state.
  - Local library commits stay in the library and remain reachable through the
    copy's `local` remote if deliberately fetched.
  - No fetch is added to `bay add`; the copy uses refs already present, so it
    stays fast and works offline.
- Cons
  - A stale library produces a stale remote-tracking ref until something
    fetches it.
  - Unpushed local commits do not travel with the bay unless fetched from
    `local` afterwards.
  - The source's local default branch is ignored when a remote-tracking ref
    exists, even if it holds newer local work.

## Decision

When `bay add <name>` copies a project, it resolves the default branch as
before. If `origin` has a ref for that branch, the copy's local default branch
starts at `refs/remotes/origin/<default>` instead of the source's local branch.
If that ref is absent, including a project with no `origin`, the copy uses the
source's local branch as before. The source's local branch being ahead, behind,
diverged, dirty, or checked out elsewhere does not change the choice. `bay add`
does not fetch `origin` or refresh the source's remote-tracking refs; it uses
them as they stand. The copy still runs its existing local-only fetch when its
only remote is `local`.

This narrows the add-by-name decision, which copied the source's local default
branch snapshot without consulting the remote-tracking ref. The exact copy
steps and default branch resolution are in [the bay design](../design/bays.md).

## Consequences

- Bays added from a library start at the fetched remote default whenever one
  exists, so unpushed library commits no longer leak into a new bay or its pull
  request.
- Local commits still live in the library and can be fetched into a bay from
  its `local` remote; `bay add` does not alter the source.
- A library that has not fetched recently produces a bay at its old
  remote-tracking commit. Running
  [the library update command](2026-12-21-update-project-libraries-from-their-remotes.md)
  or fetching the checkout refreshes what add copies.
