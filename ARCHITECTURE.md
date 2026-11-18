# Architecture

This document describes the high-level architecture of Workbay. It is meant to
give a newcomer the lay of the land. Detailed and frequently changing material
lives in [docs/design/](docs/design/) and [docs/development/](docs/development/).

## Bird's Eye View

Workbay manages three kinds of directory: the store, bays, and the archive.

```text
                 kept current by an
                 external sync tool
                         |
                         v
+-------------------------------------------+
| Store (read only)                         |
|   pristine checkouts, one per project     |
+-------------------------------------------+
           |                     |
           | git clone           | git clone
           v                     v
+---------------------+   +---------------------+
| Bay: task-a         |   | Bay: task-b         |
|   manifest          |   |   manifest          |
|   project-x/        |   |   project-x/        |
|   project-y/        |   |   project-z/        |
|   notes, scratch    |   |                     |
+---------------------+   +---------------------+
           |
           | bay close (only when nothing unsafe remains)
           v
+---------------------+
| .archive            |
|   purged after N    |
|   days              |
+---------------------+
```

The store is a set of pristine checkouts kept up to date by an external tool.
`bay add` populates a bay with a local `git clone` from the store, then points
`origin` at the project's real upstream. A clone from the same filesystem
hardlinks object files, so each bay's git data is close to free, and because the
clone reads through git it gets a consistent snapshot even while the store is
being updated.

Inside a bay, agents work across projects freely. Branches created in a bay
exist only there until they are pushed, which makes closing a bay the dangerous
operation. `bay status` and `bay close` exist to make that safe.

There is no daemon and no database. All state lives on the filesystem: the
directories themselves plus a manifest in each bay.

## Code Map

The major responsibilities are:

- **Config** -- resolves the user configuration file, applies defaults when it
  is absent, and seeds a starter file. See
  [Configuration](docs/design/configuration.md).
- **Store** -- resolves a project name to a pristine checkout and its upstream
  remote.
- **Bay** -- a task's directory, with operations to create it, report it, add
  projects to it, and archive it. A command targets a bay by slug or by the
  working directory. See [Bays](docs/design/bays.md).
- **Manifest** -- the versioned marker that identifies a bay, holding its
  creation date and, while archived, its archive date. Anything the disk can
  answer, including the bay's name, is derived when it is needed rather than
  stored.
- **Safety check** -- inspects every repository in a bay for uncommitted files,
  stashes, unpushed branches, and detached commits, and decides whether the bay
  can be closed.
- **`Cli`** -- the `bay` command and its human and `--json` output.

## Architectural Invariants

- **The store is never worked in.** Bays are populated from the store; nothing
  writes to it except the external sync tool. It holds no dependency
  directories, virtual environments, or uncommitted files.
- **Each bay is self-contained.** Repositories in a bay are full clones, never
  worktrees, so no git state is shared between bays.
- **Close archives, it doesn't delete.** A bug in the safety check should cost a
  restore, not lost work.
- **Safety checks read the disk, not the manifest.** The manifest lives in the
  bay where agents can edit or damage it, so `bay close` finds repositories by
  scanning for `.git` directories.
- **The CLI's `--json` output and the manifest are the integration contract.**
  Other tools learn about bays by calling `bay`, not by linking against it.

## Cross-Cutting Concerns

- **Distribution.** `bay` ships as a single small Rust binary with fast startup,
  since agents call commands such as `bay status` repeatedly. See
  [Implement bay in Rust](docs/decisions/2026-11-02-implement-bay-in-rust.md).
- **Squash merges.** Branches merged by squash, with the source branch deleted,
  look unpushed to git. The safety check treats a branch as safe when its tip
  matches the last commit of a merged pull request, not merely when the branch
  name matches.
- **Concurrency.** Bays isolate files, not running processes. Ports, test
  databases, and containers are out of scope.
