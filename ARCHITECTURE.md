# Architecture

This document describes the high-level architecture of Workbay. It is meant to
give a newcomer the lay of the land. Detailed and frequently changing material
lives in [docs/design/](docs/design/) and [docs/development/](docs/development/).

## Bird's Eye View

Workbay manages two kinds of directory: bays and the archive.

```text
+---------------------------+   +---------------------------+
| Project's remote          |   | Project library           |
|   https or ssh URL        |   |   ~/src/<name>            |
+---------------------------+   +---------------------------+
             |                                |
             | bay add <url>: git clone       | bay add <name>: copy
             +---------------+----------------+
                             v
+---------------------+   +---------------------+
| Bay: task-a         |   | Bay: task-b         |
|   manifest          |   |   manifest          |
|   AGENTS.md         |   |   AGENTS.md         |
|   project-x/        |   |   project-x/        |
|   project-y/        |   |   project-z/        |
|   notes, scratch    |   |                     |
+---------------------+   +---------------------+
           |
           | bay close (only when nothing unsafe remains)
           v
+---------------------+
| .archive            |
|   pruned after N    |
|   days              |
+---------------------+
```

`bay add` populates a bay either by cloning a project from its remote URL or by
copying a checkout from one of the project libraries, each a local directory of
checkouts. `bay libraries update` fetches each checkout it attempts that has an
`origin`, stopping fresh starts at the configured failure threshold unless told
to continue, and fast-forwards its local default branch when that is safe;
other commands read libraries without changing them. Each project is a full
checkout with its own refs, stash, and config, so every bay can check out `main`
at the same time and no git state is shared between bays. A copy shares file
data with the checkout
it came from through the filesystem's copy-on-write support, starts its default
branch at the fetched origin commit when one exists, and records the source
checkout as a `local` remote while `origin` stays the project's real remote.

Inside a bay, agents work across projects freely. Branches created in a bay
exist only there until they are pushed, which makes closing a bay the dangerous
operation. `bay status` and `bay close` exist to make that safe.

There is no daemon and no database. All state lives on the filesystem: the
directories themselves, a manifest in each bay, and the agent instructions
beside it.

## Code Map

The major responsibilities are:

- **Config** -- resolves the user configuration file, applies defaults when it
  is absent, and seeds a starter file. See
  [Configuration](docs/design/configuration.md).
- **Project** -- validates a repository URL, derives the directory name from
  it, and clones the repository into a bay.
- **Project library** -- finds a project by name in the configured libraries,
  lists the projects they hold, checks that git agrees an entry is a checkout of
  its own, copies a project into a bay from its origin default when available,
  and updates libraries by fetching and fast-forwarding their checkouts. See
  [Bays](docs/design/bays.md).
- **Bay** -- a task's directory, with operations to create it, list the bays,
  report one, add projects to it, archive it, restore it, and prune expired
  archives. The commands that act on one bay target it by slug or by the working
  directory. See
  [Bays](docs/design/bays.md).
- **Manifest** -- the versioned marker that identifies a bay, holding its
  creation date, optional summary and description, and, while archived, its
  archive date. Anything the disk can answer, including the bay's name, is
  derived when it is needed rather than stored.
- **Agent guidance** -- the `AGENTS.md` seeded into a bay and the skills bundled
  into the binary, printed or installed into a user's skill store. See
  [Agent guidance](docs/design/agent-guidance.md).
- **Safety check** -- inspects each project in a bay for uncommitted and
  untracked files, stashes, branches with commits on no remote, and a detached
  `HEAD`, and reports a project with no remote to push to or one git cannot
  inspect. It decides whether the bay can be closed. See
  [Bays](docs/design/bays.md#when-a-branch-counts-as-stored).
- **`Cli`** -- the `bay` command and its human and `--json` output.
- **Shell integration** -- the wrapper and completion registration `bay shell
  init` prints, the directive file a command uses to ask the wrapper to change
  directory, and the candidate values completion offers. See [Shell
  integration](docs/design/shell-integration.md).

## Architectural Invariants

- **Each bay is self-contained.** A project in a bay is a full checkout with its
  own refs, stash, index and config, never a worktree of another checkout, so no
  git state is shared between bays. A copy drops the source's worktree
  registrations and its other branches for the same reason.
- **A local path is never cloned from, and a copied project keeps the `origin`
  its source had.** `bay add` accepts https, ssh, and scp-like URLs, and rejects
  git's other transports, because `ext::` runs a command and a local path would
  clone whatever the caller can reach rather than a remote. A project on this
  machine is added by name from a project library, which copies the checkout
  and inherits its remotes, warning when it has none of its own.
- **Libraries are updated only by `bay libraries update`.** It fetches each
  attempted checkout with an `origin`, stopping fresh starts at the failure
  threshold unless `--continue-on-failure` is given, and fast-forwards an
  existing local default branch only when that is safe, never switching
  branches, stashing, cleaning, or rebasing. Other commands read libraries
  without writing to them.
- **Close archives, it doesn't delete.** A bug in the safety check should cost a
  restore, not lost work. Deleting an archive is a separate explicit decision,
  made by `bay prune` under the retention policy.
- **Safety checks read the disk, not the manifest.** The manifest lives in the
  bay where agents can edit or damage it, so `bay close` finds repositories by
  scanning for `.git` directories.
- **The CLI's `--json` output and the manifest are the integration contract.**
  Other tools learn about bays by calling `bay`, not by linking against it.
- **A command moves the shell only through the directive file.** stdout carries
  results, so a command never prints a directory for a shell to read. The shell
  wrapper reads one path from `BAY_DIRECTIVE_FILE` and nothing else, which keeps
  the channel narrow enough to stay predictable as commands are added.
- **Agent guidance comes from the binary.** A bay's `AGENTS.md` points at
  `bay skills get`, and an installed skill is a stub that points at the same
  guide, so a `bay` release does not require an update for an installed copy to
  be current in content. A bay never carries its own copy of a skill, so there
  is one source of truth.

## Cross-Cutting Concerns

- **Distribution.** `bay` ships as a single small Rust binary with fast startup,
  since agents call commands such as `bay status` repeatedly. The binary also
  carries the agent guidance: `bay create` seeds `AGENTS.md`, and `bay skills`
  prints the bundled skill guides or installs their stubs. See
  [Implement bay in Rust](docs/decisions/2026-11-02-implement-bay-in-rust.md).
- **Squash merges.** Branches merged by squash, with the source branch deleted,
  look unpushed to git. The safety check also treats a branch as stored when
  merging it into the remote's default branch would change nothing, which is
  what a squash merge leaves behind. It reads only what the bay has fetched, so
  it needs no network and no merge-request lookup.
- **Concurrency.** Bays isolate files, not running processes. Ports, test
  databases, and containers are out of scope.
