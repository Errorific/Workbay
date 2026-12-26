---
title: Locate bays by a manifest inside each bay
date: 2026-11-16
status: accepted
references:
  - ../design/bays.md
  - ../design/configuration.md
  - 2026-11-13-store-user-configuration-in-xdg-toml.md
  - 2026-11-18-name-bays-by-their-directory.md
  - 2026-12-26-record-bay-purpose-as-summary-and-description.md
  - 2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md
superseded_by: null
---

# Locate bays by a manifest inside each bay

## Context

Workbay has no daemon and no database. A bay is a directory on a laptop that a
person and their agents work in for a task, and it has to remain usable across
sessions, binary upgrades, and crashes. Later commands need to answer three
questions: which directories are bays, which task each one belongs to, and when
it was created or archived. Tools outside `bay`, including pi extensions and a
Hindsight integration, need those answers too, without linking against the
binary.

The bay's contents are the second half of the problem. A bay accumulates
project clones, notes, scratch files, and git state. Those facts can be read
from the disk whenever they matter. The safety check that runs before
archiving exists precisely because the disk has to be inspected rather than
trusted from a record.

Two things follow. Where does the answer to "is this a bay" live, and what is
worth storing in it?

## Options Considered

### A central index or registry

- Pros: one fast answer to "what bays exist", with room for leases, ownership,
  or a slot pool.
- Cons: every entry can go stale when a directory is moved or removed by hand,
  so the index needs locking, repair, and a reconciliation story.
  - It contradicts the no-daemon, no-database constraint, and a bay's existence
  is already proven by its directory.
  - Worktrunk needs no registry because git stores a worktree's admin data
  inside the worktree. A bay has the same shape: it exists for one task and is
  never recycled, so existence is the whole question.

### Directory existence alone, with no manifest

- Pros: nothing to write, nothing to corrupt, nothing to version.
- Cons: no slug, creation date, or archive date, so a bay's identity would have
  to come from its directory name alone.
  - Any directory placed in the root would be treated as a bay, including one
  a person created for an unrelated reason.
  - There would be no way for a tool to tell a bay from a random directory.

### A visible manifest at the bay root

- Pros: the directory itself proves it is a bay, and the manifest supplies the
  identity and dates.
  - It is inspectable with `cat` or `jq`, which matters when recovering
  something from a bay or an archive.
  - It needs no daemon, no lock file, and no key management.
  - A manifest that holds only underivable facts cannot disagree with the disk.
- Cons: one more file in the workspace root, which has to be written atomically
  and versioned.

### A hidden manifest, such as `.workbay.json` or `.workbay/bay.json`

- Pros: keeps the workspace root tidy and out of the way of the files the task
  produces.
- Cons: hides the marker that distinguishes a bay from an unrelated directory,
  where visibility is the point.
  - A hidden directory holding per-bay state is premature while the manifest is
  the only per-bay file.

### `bay.json` versus `workbay.json`

- Pros of `bay.json`: shortest, and matches the command people type.
- Cons of `bay.json`: "bay" is an ordinary English word, so the name is
  ambiguous outside the bay it sits in, and it names the binary rather than the
  project.
- Pros of `workbay.json`: consistent with the `workbay` configuration directory
  and the crate, unambiguous, and durable if the binary is ever renamed.
- Cons of `workbay.json`: four more characters to type.

### Store the project list and status in the manifest

- Pros: one file to read for a bay's contents as well as its identity.
- Cons: a second answer to a question the disk already answers. A clone that
  fails halfway, a project directory an agent deletes, or a directory an agent
  renames all make the stored list wrong while the directory is right.
  - The safety check has to inspect the disk regardless, so it cannot rely on
  the stored list, and then the stored list is a claim with no consumer.

## Decision

Each bay holds a `workbay.json` manifest in its root. It records `version`, the
`slug`, `created_at`, and `archived_at` while archived, and nothing else. The
project list and everything the safety check reports are derived from the disk
when they are needed. The file is written by temporary file and rename, so an
interrupted write cannot leave a truncated manifest.

Bays live in a root directory, set by `workbays_root` in the user
configuration, which defaults to `~/workbays`. A directory under that root is a
bay when it contains `workbay.json`. There is no index.

The manifest is named after the project rather than the binary, matching the
decision to put user configuration in `workbay/config.toml`. The root is a
plain directory under the home directory rather than an XDG data directory
because a bay is a workspace a person navigates to, opens in an editor, and
deletes by hand, not application data.

## Consequences

- Bays are self-describing. They survive the loss of any future cache, a binary
  upgrade, and being copied to another machine.
- Discovering bays costs one directory read per entry in the root, which is
  fine for the dozens a person accumulates and can be cached later without
  becoming authoritative.
- Nothing that matters for safety is read from the manifest, so an agent that
  edits or damages it cannot hide uncommitted work.
- A directory created without a manifest is never adopted. If a process is
  killed between creating the directory and writing the manifest, the leftover
  directory has to be removed by hand, and `bay` will report it rather than
  guess.
- The manifest name and format are a public contract alongside each command's
  `--json` output. The format is versioned from the start, and a pre-release
  change that existing bays cannot be read under bumps `version`.
