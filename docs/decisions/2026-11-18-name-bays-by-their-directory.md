---
title: Name bays by their directory
date: 2026-11-18
status: accepted
references:
  - 2026-11-16-locate-bays-by-a-manifest-in-each-bay.md
  - 2026-11-17-archive-bays-inside-the-workbays-root.md
  - ../design/bays.md
  - 2026-12-26-store-bay-descriptions-and-lock-manifest-writes.md
superseded_by: null
---

# Name bays by their directory

## Context

A bay's directory name is the name a person types, sees in a listing, and opens
in an editor. Until now the manifest also recorded it as `slug`, because the
manifest was the answer to "which task is this directory" and because an
archived bay's directory name is not only the name: it is the archive date and
the name together.

That record is a second answer to a question the disk answers. `bay create`
validates a name and uses that one string for the directory and the manifest,
so the two agree when they are written and can only drift afterwards. They
drift as soon as somebody renames a bay by hand, which is what a person does
when a task turns out to be called something else. Then the two answers
disagree with no rule for which one is right: `bay status` reports a bay named
one thing living in a directory named another, and `bay close` archives it
under the stored name rather than the name on disk.

The manifest already holds only what cannot be derived. It applies that rule to
the project list and to everything the safety check reads from the disk. The
name is derivable from the path, so it belongs outside the manifest too.

## Options Considered

### Keep the stored name, and let the manifest win

- Pros: an archived bay carries a readable name in a structured field rather
  than one encoded in its directory name.
- Cons: the rule has to be stated, remembered, and implemented, and it makes a
  hand rename a lie rather than an edit.
  - `bay` already has to defend against a stored name that is not a usable
    directory name, falling back to the directory name for the archive.

### Keep the stored name, and let the directory win

- Pros: the friction disappears without a format change.
- Cons: both answers still exist and one is permanently ignored, so every
  reader has to know which. The stored copy would be a field nothing reads.

### Make the directory name opaque and keep the stored name

- Pros: no duplication by construction, and renaming is a manifest edit.
- Cons: a bay would no longer be named after its task in a listing, a shell, or
  an editor, which is what makes a bay a workspace a person navigates rather
  than a record.

### Take the name from the directory

- Pros: one answer, and it is the one the person sees. Creating a bay cannot
  produce a mismatch, and a hand rename renames the bay.
  - It removes the fallback for an unusable stored name, because the directory
    name is the name.
  - It follows the manifest's existing rule for the project list and for
    everything the safety check reads from the disk.
- Cons: an archived bay's directory name is the archive date and the name, so
  reading the name back from an archive means decoding a name that `bay` wrote.
  - A directory renamed by hand can be named outside the slug grammar, so the
    name reported for it is not necessarily one `bay create` would accept.

## Decision

A bay's name is the name of its directory. The manifest records `version`,
`created_at`, and `archived_at` while archived, and nothing else.

This narrows
[Locate bays by a manifest inside each bay](2026-11-16-locate-bays-by-a-manifest-in-each-bay.md)
to a marker with dates. The manifest still proves a directory is a bay, and it
still holds only what the disk cannot answer, but the name is no longer one of
those facts. It also narrows the authority rule in
[Archive bays inside the workbays root](2026-11-17-archive-bays-inside-the-workbays-root.md):
`bay close` names an archived bay after the live directory's name, and the
manifest is authoritative for `archived_at` alone.

The field is removed as though it had never been stored. Workbay is pre-release
and no bays exist outside development, so the format stays at version 1.

A command that archives a bay reports it under the name it had before the
move, which is the name of the live directory it renamed. The name is carried
across the rename rather than read back out of the archive, so closing a bay
never decodes an archive directory name.

## Consequences

- One answer to "what is this bay called": the directory. A hand rename is a
  rename rather than a disagreement, and `bay status` and `bay close` follow
  it.
- The archive name is built from the live directory name alone, so the fallback
  for an unusable stored name disappears, along with the possibility of a
  stored name sending a bay outside the archive. The archive date is the only
  part of the name that `bay` chooses.
- `bay create` still validates the name it is given, because that name becomes
  a directory name and part of an archive name. The grammar applies to names
  `bay` creates and to names given on the command line; a bay renamed by hand
  carries whatever name its directory has.
- `--json` output keeps its `slug` field, so the shape consumers parse is
  unchanged, but its value is now the directory name and is not certain to be
  one `bay create` would accept. A bay found in the archive, rather than closed
  by the command that reports it, needs its name decoded from the archive
  directory name; that is deferred along with recognising an archived bay as a
  target.
