---
title: Archive bays inside the workbays root
date: 2026-11-17
status: accepted
references:
  - ../design/bays.md
  - 2026-11-16-locate-bays-by-a-manifest-in-each-bay.md
  - 2026-11-18-name-bays-by-their-directory.md
  - 2026-11-30-restore-an-archived-bay.md
  - 2026-12-20-prune-archived-bays-by-the-manifest-archive-date.md
superseded_by: null
---

# Archive bays inside the workbays root

## Context

`bay close` disposes of a bay, and a bug in it must cost a restore rather than
the work. That rules out deleting the directory. The replacement for deleting
is moving the bay somewhere out of the way, which needs three answers:

- Where the archive lives, given that a bay is a directory a person navigates
  to and may have filesystem boundaries around it.
- What an archived bay is called, given that two archives of the same bay must
  not collide and that something has to decide when an archive is old enough to
  purge.
- Which record of the archive date is authoritative, the manifest or the
  directory name, given that both can hold one and the directory may outlive a
  readable manifest.

The archive also has to be findable by a person recovering work, and must never
be mistaken for a live bay.

## Options Considered

### A second configured root, such as `~/workbay-archive`

- Pros: live bays and archived bays are plainly separate; the archive can live
  on another volume.
- Cons: two settings instead of one, and the two roots can be on different
  filesystems, which turns close into a copy across devices that can fail
  halfway.
  - A person who sets one root and not the other gets a close that cannot
    succeed, discovered at the point of failure rather than at setup.

### A nested `.archive` directory inside the workbays root

- Pros: one setting, and the move is a `rename` on one filesystem, so it is
  atomic and cannot half-happen.
  - Live discovery is already "real directories directly below the root", and
    the root is scanned for bays; a dotfile is excluded by construction, so the
    archive can never be listed as a bay.
  - Purging and listing work within the same tree a person already knows.
- Cons: archived bays sit inside the same root as live ones, so a boundary
  granted at the root exposes both. The rule that follows is that a worker is
  granted its own bay, never the root.

### Naming: `<timestamp>` versus a sequence number or a hash

- Pros of a timestamp: sorts chronologically, needs no coordination, and
  carries the archive date readably.
- Cons of a timestamp: collides for two archives of the same bay in the same
  second, which is why the slug is part of the name.
- A sequence number needs a scan to pick the next value, and a hash tells a
  person nothing.

### Timestamp format: RFC 3339 versus compact digits

- `2026-11-17T22:14:12Z` matches the manifest field and is instantly readable.
- `20261117T221412Z` sorts lexically, needs no quoting in a shell, and contains
  no characters a filesystem or an archive tool dislikes.
- Epoch seconds sort and are shortest, but need conversion to be read by a
  person looking at a directory listing.

### Authority: the directory name versus the manifest

- The name: always present, readable without parsing anything, and survives a
  damaged manifest.
- The manifest: written by the same code that created the name, structured, and
  already read by every command.

## Decision

Archived bays live in `<workbays_root>/.archive/`, and `bay close` renames a
bay there as `<YYYYMMDDTHHMMSSZ>-<slug>`. The timestamp is UTC, recorded once
within a close and used for both the directory name and the manifest's
`archived_at`, so the two agree within that close. The slug in the name comes
from the manifest, falling back to the bay's directory name when the manifest
does not hold a valid bay name, because a manifest is not trusted to choose
where its bay moves.

The manifest is authoritative for `slug` and `archived_at`. The directory name
is a convenience: it sorts the archive, and it is what lets retention age an
entry when the manifest is missing or unreadable. Being the thing retention
reads is not the same as being the record of when a bay was archived, and
where the two disagree, the manifest wins.

## Consequences

- The move itself is one atomic rename within a filesystem, so a bay cannot be
  half-moved, and restoring a bay is a rename back out of `.archive` with the
  prefix stripped. The manifest is written before that rename, so a move that
  fails leaves a bay recorded as archived while still live, which a repeated
  close repairs.
- Retention is a lexical comparison over directory names, which is why the
  timestamp format carries no punctuation and orders chronologically.
- Two archives of the same slug never collide, because the timestamp differs
  and the slug is part of the name.
- Anything granted access to the workbays root gains access to the archive too.
  The sandbox design already constrains a worker to its own bay, so this costs
  nothing there, but it rules out granting the root.
- The archive date exists in two places and can drift. Nothing reads the
  directory name to repair the manifest and nothing treats the name as the
  record of when a bay was archived, so a bay left in the live root by a failed
  move, or by a restore, reports the date its manifest holds until it is closed
  again.
- A bay is archived a second time at a different second without conflict, so
  restoring and closing again does not need special handling in the name.
