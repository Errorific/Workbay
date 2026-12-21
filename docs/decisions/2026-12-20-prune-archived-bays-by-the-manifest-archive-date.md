---
title: Prune archived bays by the manifest archive date
date: 2026-12-20
status: accepted
references:
  - 2026-11-17-archive-bays-inside-the-workbays-root.md
  - ../design/bays.md
  - ../design/configuration.md
superseded_by: null
---

# Prune archived bays by the manifest archive date

## Context

Workbay keeps closed bays in `<workbays_root>/.archive` so that a mistaken
close costs a restore rather than lost work. Archives cannot grow without bound,
so an explicit `bay prune` command removes archived bays once they are past a
retention period. Deciding whether an archive is old enough needs a record of
when it was archived. The archive directory name carries a timestamp, and the
manifest carries `archived_at`.

The earlier archive decision made the manifest authoritative for the archive
date, but also said the directory name was what let retention age an entry when
the manifest was missing or unreadable, and described retention as a lexical
comparison over directory names. A manifest that cannot report an archive date
cannot be aged reliably, and treating a missing or corrupt manifest as old
enough to delete risks removing a bay whose state `bay` cannot inspect.

## Options Considered

### Age from the directory name

- Pros: always present, readable without parsing a manifest, and survives a
  damaged manifest.
- Cons: not authoritative, so a hand-moved or renamed entry can carry a
  misleading stamp. A damaged manifest would still allow deletion without a
  trustworthy archive date, and it disagrees with the manifest being the record
  of `archived_at`.

### Age from the manifest and report entries it cannot age

- Pros: uses the authoritative record, and never deletes a bay whose archive
  date is missing or invalid.
- Cons: an archive with a damaged manifest stays on disk until repaired or
  removed by hand, so it is never pruned automatically.

## Decision

`bay prune` ages archived bays only by the manifest's `archived_at`. Each run
calculates one UTC cutoff from the configured retention
(`archive_retention_days`, default `30`, overridable with `--days`) and removes
only real archived bays whose `archived_at` is strictly before that cutoff. The
archive directory timestamp is never read as an age.

An entry that is not a bay, has an unreadable manifest, or records no valid
`archived_at` is reported and left in place. Prune is explicit: no other command
runs it. Removal is permanent and the first failure aborts the run, reporting
what was already removed. This narrows the archive decision's claims about
retention reading directory names; the rest of that decision stands.

## Consequences

- A missing or corrupt archive date blocks pruning of that bay rather than
  risking deletion without a record. An operator can repair the manifest or
  remove the entry deliberately.
- A bay moved into the archive by hand can still be pruned when its manifest
  records `archived_at`, regardless of its directory name.
- Retention no longer depends on the archive timestamp format for correctness.
  The timestamp format remains for sorting and collision avoidance.
- Automatic pruning remains deferred. Adding it requires deciding how a prune
  failure and the retention default should affect the command that triggers it.
