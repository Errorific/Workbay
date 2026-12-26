---
title: Serialize manifest writes with a sidecar lock
date: 2026-12-26
status: accepted
references:
  - 2026-11-16-locate-bays-by-a-manifest-in-each-bay.md
  - 2026-11-17-archive-bays-inside-the-workbays-root.md
  - 2026-11-30-restore-an-archived-bay.md
  - 2026-12-26-record-bay-purpose-as-summary-and-description.md
  - ../design/bays.md
superseded_by: null
---

# Serialize manifest writes with a sidecar lock

## Context

The manifest has become a mutable shared record. Until descriptions were added,
its fields were written once at creation or by a single command, so there was
no cross-writer race. Now setting or clearing a description can run at the same
time as `bay close` or `bay restore` rewriting `archived_at`, and readers
expect every manifest they read to be complete.

Manifest writes replace `workbay.json` with a temporary file followed by a
rename. Locking the manifest inode therefore does not provide stable mutual
exclusion: after the rename, later openers reach a different inode. A lock must
survive ordinary manifest replacement, coordinate separate processes on one
laptop without a daemon, and release without stale-lock recovery when a process
exits or crashes. Readers do not need to lock because atomic rename always
exposes a complete manifest.

## Options Considered

### Lock the manifest file directly

- Pros: no extra file beside the manifest.
- Cons: an advisory lock on the old inode does not cover the new inode created
  by the rename. Carrying the lock to the temporary file and across the rename
  works, but requires every writer to follow a two-inode verification protocol.

### Lock the bay directory descriptor

- Pros: no extra file in the bay, and the lock follows the directory across
  close and restore.
- Cons: less familiar than a sidecar and still requires path-identity
  revalidation for waiters after a bay moves.

### Delete a temporary lock file after use

- Pros: no persistent hidden file is left in the bay.
- Cons: unlinking a lock file while another process holds it splits waiters
  across different inodes. Removing or recovering stale lock files also adds
  failure handling that kernel-held locks do not need.

### Use a persistent sidecar lock file

- Pros: `flock` has a stable inode, release is automatic on process exit or
  crash, and no cleanup or stale-lock recovery is needed. It is the conventional
  pattern for files updated by temporary file and rename.
- Cons: one extra hidden file appears in the bay. The file must never be
  unlinked while the bay exists, because unlinking it splits waiters across
  different inodes.

## Decision

Every manifest mutation locks `.workbay.lock` in the bay root with an exclusive
advisory lock. The sidecar is created lazily on first use, including during
`bay create`, is never unlinked for as long as the bay exists, and is recreated
if a user deletes it. A writer retries `try_lock` until it acquires the lock or
30 seconds pass, then reports a timeout naming the lock path.

Lock acquisition records the identity of the directory at the bay path when
acquisition begins. After acquiring the lock, the writer verifies that the path
still refers to that same directory, because `bay close` or `bay restore` may
have moved it while the writer waited. A missing or replaced bay fails with a
path-changed error before the manifest read or write under the lock, unless
acquisition times out waiting on a replacement directory's held lock.

The identity check is scoped to lock acquisition, not to earlier checks the
caller made. Opening or creating `.workbay.lock` happens before the comparison,
so a replacement directory at the path can receive a lock file, or a waiter can
time out on its held lock instead of reporting the mismatch.

`bay close` and `bay restore` hold the lock across their manifest write and
directory rename. `bay restore` checks destination occupancy before locking,
so a refusal at that point creates nothing; it repeats the check under the lock
for a destination that appears while waiting, after the lock sidecar may have
been created in the archive. All manifest mutations, including future fields,
use the same lock helper and path revalidation. Readers stay lock-free.

## Consequences

- Concurrent field updates cannot overwrite each other, and updates that land
  after `bay close` has completed its status check survive into the archived
  manifest. `bay restore` reads and writes the manifest under the same lock
  rather than using a separate status check.
- The kernel releases the lock on process exit or crash, so there is no stale
  lock state to detect or clear.
- `.workbay.lock` is visible in the bay directory, including in listings that
  show dotfiles. Its presence must not be read as meaning the bay is locked;
  only the kernel lock state means that.
- The lock file moves with the bay and is removed with an archived bay on prune.
- Any future mutable manifest field inherits the same protocol rather than
  introducing a second locking mechanism.
