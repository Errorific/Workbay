---
title: Store bay descriptions and serialize manifest writes with a sidecar lock
date: 2026-12-26
status: accepted
references:
  - 2026-11-16-locate-bays-by-a-manifest-in-each-bay.md
  - 2026-11-18-name-bays-by-their-directory.md
  - 2026-11-30-restore-an-archived-bay.md
  - ../design/bays.md
superseded_by: null
---

# Store bay descriptions and serialize manifest writes with a sidecar lock

## Context

A bay's name is chosen before the work is understood, and the name is its
directory name, which is deliberately not mutable. A person looking at
`bay list` therefore had no quick answer to what a bay was for. Agents and
users working inside a bay need to record that purpose after investigation.

Two descriptions serve different views: a short single-line summary for the
listing and a longer free-form description for targeted reading. Both are
supplied by a person or agent in the bay, and both must survive archiving and
restoring.

The manifest holds only facts that cannot be derived from the disk. A
description is intent, so it belongs in the manifest. But until now every
manifest field was written once, apart from dates written by a single
command. A description is mutable while the bay is live, and its update can
race with `bay close` or `bay restore` rewriting `archived_at`. The manifest
write replaces the file by rename, so locking the manifest inode itself does
not provide stable mutual exclusion.

## Options Considered

### Store descriptions in separate files

- Pros: no mutable manifest fields, no cross-field write race, and a user can
  edit the files directly.
- Cons: splits a bay's identity across files, adds two files to read in every
  listing, and keeps descriptions out of the manifest that external tools
  already read.

### Add manifest fields and lock the manifest file directly

- Pros: no extra file beside the manifest.
- Cons: `manifest::write` writes a temp file and renames it over the manifest.
  A lock on the old inode does not protect the new path, because later openers
  reach a different inode. Carrying the lock from the old inode to the temp
  file and across the rename works, but requires every writer to follow a
  two-inode verification protocol.

### Add manifest fields and lock the bay directory descriptor

- Pros: no extra file in the bay, advisory flock does not affect other
  processes writing files inside the directory, and the lock follows the
  directory across close and restore.
- Cons: directory locking is less familiar than a sidecar, is Unix-specific,
  and still needs path-identity revalidation for waiters after a bay moves.

### Add manifest fields and use a persistent sidecar lock file

- Pros: `flock` has a stable inode, release is automatic on process exit or
  crash, and no cleanup or stale-lock recovery is needed. A persistent sidecar
  is the common pattern for files updated by temp file and rename, and the
  same pattern is used by tools such as Worktrunk for atomically replaced
  configuration.
- Cons: one extra hidden file appears in the bay. The file must never be
  unlinked, because unlinking while another process holds the lock splits
  waiters across different inodes.

## Decision

Store two optional fields in `workbay.json`: `summary` and `description`.
Unset fields are omitted from serialization. `summary` is trimmed, rejects
empty values, all control characters, and Unicode line or paragraph
separators, and is limited to 180 Unicode characters. `description` is trimmed,
rejects empty values and control characters other than newline and tab, and has
no length limit. The manifest version remains 1 because the fields are optional
and older binaries preserve unknown fields. Stored values are validated against
their trimmed form; hand-edited values that are empty, untrimmed, too long, or
contain disallowed characters warn on stderr, while readers expose trimmed
usable values and treat whitespace-only values as unset.

Users and agents set them through `bay summary` and `bay description` with
`set` and `clear` actions; `bay create` accepts `--summary` and
`--description`. Values come from arguments or stdin. Getters return the
shared bay JSON record with `--json`, and fail with an error when the field is
unset. `bay list` shows the summary, falling back to the first line of the
description, truncated to 60 characters. Invalid values found in a
hand-edited manifest are reported on stderr but the manifest remains readable.

Every manifest mutation locks `.workbay.lock` in the bay root with an
exclusive advisory lock. The sidecar is created lazily on first use, including
during `bay create`, is never removed, and is recreated if a user deletes it.
The lock wait times out after 30 seconds. After acquiring the lock, a writer
verifies that the bay path still refers to the same directory, because close
or restore may have moved it while the writer waited. `bay close` and
`bay restore` hold the lock across their manifest write and directory rename;
readers stay lock-free because atomic rename always exposes a whole manifest.

## Consequences

- Descriptions travel with the bay into the archive, return on restore, and
  are removed with the bay on prune.
- The manifest is now a mutable shared record. Any future mutation must use
  the same lock helper and revalidation.
- `.workbay.lock` is visible in the bay directory, including in listings that
  show dotfiles. Its presence must not be read as meaning the bay is locked;
  only the kernel lock state means that.
- `bay status` human output remains focused on safety and does not print the
  descriptions. A separate `bay show` overview is deferred.
- The bundled agent guidance tells agents to maintain the descriptions through
  `bay`, not by editing the manifest.
