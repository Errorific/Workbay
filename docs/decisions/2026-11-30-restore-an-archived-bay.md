---
title: Restore an archived bay by its archive name
date: 2026-11-30
status: accepted
references:
  - ../design/bays.md
  - 2026-11-17-archive-bays-inside-the-workbays-root.md
  - 2026-11-18-name-bays-by-their-directory.md
superseded_by: null
---

# Restore an archived bay by its archive name

## Context

`bay close` moves a bay to `<root>/.archive/<YYYYMMDDTHHMMSSZ>-<name>` instead
of deleting it, so a wrong close costs a restore. Until now restoring was a
manual rename, which left the operator to build the path by hand and left the
manifest recording an archive date on a live bay.

A restore command has to answer four questions:

- What identifies the archived bay, given that its manifest may be damaged and
  no longer holds its name.
- What name the bay returns to, given that the archive name carries both a date
  and the name.
- What happens when that name is already taken in the root.
- What the manifest says once the bay is live again.

## Options Considered

### Identifying the bay: the archive directory name versus the manifest

- The directory name: always present, readable without parsing anything, and
  the thing a person sees in a listing of the archive.
- The manifest: requires a successful read before anything can be restored,
  which is the case where a restore is most likely to be wanted. It also no
  longer holds the bay's name, so it cannot answer the second question at all.
- Scanning the archive for a matching manifest: ambiguous when two archives
  hold bays of the same name, and it reads every entry to answer a question the
  directory listing already answers.

### Target name: strip the archive date versus a suffix on collision

- Stripping the date yields the name the bay had when it was closed, which is
  what the rename into the archive preserved and what a person remembers.
- A suffix or counter on collision would restore a bay under a name it never
  had, and leave the caller to work out which entry they got.

### Collision: refuse versus suffix versus restore over the occupant

- Refusing names the occupant and changes nothing.
- Restoring over the occupant would destroy whichever of the two bays is older,
  and merging two directories is not something a restore can decide.

### Manifest: clear `archived_at` versus leave it for the next close

- Clearing it keeps the manifest honest: a live bay records no archive date, so
  `bay status` reports it as live.
- Leaving it means a restored bay reports an archive date until it is closed
  again, which is the drift the archive decision accepted for a hand restore.

## Decision

`bay restore <name>` takes the name of a directory in the archive, including the
archive date, and restores it to `<root>/<name>`, where the name is the argument
with a leading `YYYYMMDDTHHMMSSZ-` removed. An entry whose name carries no such
date keeps its whole name, so a bay moved into the archive by hand can still be
restored. A path that already holds anything is an error that names it, and
nothing is moved.

The manifest's `archived_at` is cleared and written before the rename, so a
failed move leaves the entry in the archive without the date, which a repeated
restore repairs.

The name is validated as a single directory name, and so is the name the date
leaves behind, before the configuration is read. It is not held to the slug
grammar, because `bay close` archives a bay renamed by hand under whatever name
its directory has, and that name has to come back.

## Consequences

- A restored bay is an ordinary live bay: `bay status` reports it without an
  archive date, and a later `bay close` archives it again under a new date.
- This narrows
  [Archive bays inside the workbays root](2026-11-17-archive-bays-inside-the-workbays-root.md):
  a bay restored by the command no longer reports the archive date its manifest
  held. That decision's rule still holds, because the manifest remains the
  authority and the command rewrites it; only a hand restore still leaves the
  date in place.
- Restoring discards nothing, so the safety check does not run. Refusing to
  restore on dirty work would protect nothing and would block recovering a bay
  that was archived while dirty.
- The archive remains sorted by date: a bay that is restored and closed again
  gets a later date and sorts last.
- A name taken in the root has to be resolved by hand, either by restoring the
  occupant or by moving it out of the way. The error names the path, so the
  caller knows which one to deal with.
