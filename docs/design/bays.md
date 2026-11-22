# Bays

A bay is the directory that holds one task's work. It contains the task's
manifest and, as the task grows, the projects it touches. This document covers
where bays live, what the manifest holds, how a command targets a bay, and how
`bay create`, `bay add`, `bay status` and `bay close` work.

For why a bay holds a manifest rather than being recorded in an index, see
[Locate bays by a manifest inside each bay](../decisions/2026-11-16-locate-bays-by-a-manifest-in-each-bay.md).

## Where bays live

Every live bay lives in a workbays root. The root is the `workbays_root` setting in
the [user configuration](configuration.md), and it defaults to `~/workbays`.

| Condition | Root |
|---|---|
| `workbays_root` is set and absolute | That path |
| `workbays_root` is set with a leading `~` and `HOME` is an absolute path | That path, with `~` expanded |
| `workbays_root` is set with a leading `~` and `HOME` is empty or relative | Kept as written; commands that need the root fail until `HOME` is absolute |
| `workbays_root` is unset and `HOME` is an absolute path | `~/workbays` |
| `workbays_root` is unset and `HOME` is empty or relative | `~/workbays`, unexpanded; commands that need the root fail until `HOME` is absolute |

A bay is a directory directly inside the root, named after its slug, so a bay
named `fix-retry` lives at `<root>/fix-retry`.

## The manifest

Every bay has a `workbay.json` manifest in its root:

```json
{
  "version": 1,
  "created_at": "2026-11-16T05:12:34Z"
}
```

| Field | Type | Meaning |
|---|---|---|
| `version` | integer | Version of the manifest format, currently `1` |
| `created_at` | string | When the bay was created, as RFC 3339 in UTC to the second |
| `archived_at` | string, optional | When the bay was archived. Absent while the bay is live, except after a failed move or a restore, until the bay is closed again |

The bay's name is the name of its directory. Nothing stores it, so a rename is
a rename: every command reports and archives the bay under the name the
directory has. See
[Name bays by their directory](../decisions/2026-11-18-name-bays-by-their-directory.md).

Only facts that cannot be derived from the disk are stored. The bay's name,
the projects a bay holds, the files that are not in any project, uncommitted
changes, stashes, and branches with commits on no remote are all read from the
bay when they are needed. A stored copy would be a second answer to a question
the disk already answers, and the copy is the one that goes stale.

The manifest is written atomically: a temporary file in the bay, synced, then
renamed over `workbay.json`, then the directory itself is synced. An
interrupted write therefore leaves either the whole previous manifest or the
whole new one, never a truncated one.

`version` identifies the manifest's shape. Workbay is pre-release, so the
format can still change; a change that an existing manifest cannot be read
under bumps `version`.

A command that rewrites the manifest keeps the fields it does not understand,
so a bay written by a later version is not damaged by an older `bay` closing
it.

The manifest and each command's `--json` output are the integration contract.
Tools learn about a bay by reading them, not by linking against `bay`.

## Finding a bay

A directory under the root is a bay when it contains `workbay.json`. Nothing
else records a bay's existence: no index, no database, and no daemon. A
directory without a manifest is not a bay, and `bay` never adopts it or writes
into it. `bay create` refuses an existing path of any kind for the same reason.

A bay is a real directory holding a real file. A symbolic link is not a bay,
even when it points at one, and a manifest that is not a regular file does not
make one. A bay is archived by renaming its directory, so following a link
would move the link and leave the bay's contents where they are. The root
itself may be reached through a symbolic link, which is how a root on another
volume is usually set up: it is the bay's own path and its manifest that must
be real.

## Targeting a bay

A command that acts on one bay takes an optional slug. With a slug it targets
`<root>/<slug>`; without one it targets the bay that holds the working
directory. `bay add`, `bay status` and `bay close` follow this rule.

The working directory is mapped to a bay by its first path component below the
root, so a command run anywhere inside a bay, including inside a project inside
it, targets that bay. The root itself holds no bay, and neither does anything
outside it. Because the operating system reports a working directory with
symbolic links resolved, a directory reached through a link that leaves the bay
is reported as outside any bay.

A target is confirmed by its manifest, so a slug with no directory behind it, a
directory with no `workbay.json`, a workbays root that is missing or is not a
directory, and a working directory outside the root each report a distinct
error rather than being treated as an empty bay. Reading a bay never creates
the root; only `bay create` does that. A slug given to a command is validated
exactly as `bay create` validates one, which also stops a value such as
`../elsewhere` from naming a directory outside the root. A bay renamed by hand
to a name outside that grammar therefore cannot be named on the command line;
it is reached by the working directory instead.

An archived bay is not the bay a command targets, wherever the archive turns out
to live, so a command run inside one reports an error rather than acting on it.
Recognising an archived bay as a target is deferred until something needs it;
the archive's location is settled in
[Archive bays inside the workbays root](../decisions/2026-11-17-archive-bays-inside-the-workbays-root.md).

## `bay create <slug>`

`bay create` creates the bay directory and its manifest:

1. Validate the slug. A name that could not be a single safe directory name is
   rejected before anything is written.
2. Resolve the workbays root from the configuration and create it if it is
   missing.
3. Create `<root>/<slug>` exclusively, so an existing directory or file is an
   error that names the path.
4. Write the manifest.

If the manifest cannot be written the directory is removed again, so a failed
attempt does not block the next one. A process killed between steps 3 and 4 can
leave a directory with no manifest behind. It is not a bay and `bay` will not
touch it; remove it by hand before reusing the name.

### Slugs

A slug is lowercase ASCII letters, digits, and hyphens. It must start and end
with a letter or digit, and it is at most 64 characters.

Names are rejected rather than normalised, so a bay is created in a directory
named what was typed. Lowercase is required because a slug becomes a directory
name, an archive name, and someday part of a git ref, and because a
case-insensitive filesystem would let two bays with names differing only in
case collide.

The grammar applies to the name `bay create` is given and to one given to a
command that targets a bay, because each identifies a directory. A bay renamed
by hand carries whatever name its directory has, which need not be one `bay`
would have created.

### Output

```console
$ bay create fix-retry
✓ Created bay fix-retry at ~/workbays/fix-retry
```

The path is abbreviated with `~` when it is below the home directory.

`--json` prints the same information for tools:

```json
{
  "path": "/home/woba/workbays/fix-retry",
  "version": 1,
  "slug": "fix-retry",
  "created_at": "2026-11-16T05:12:34Z"
}
```

`path` is absolute, rendered lossily when it is not valid UTF-8. `created_at`
and `archived_at` are the manifest's. `slug` is the bay's name, which is the
name of its directory, and it is rendered lossily the same way `path` is.
Fields may be added, so consumers must ignore keys they do not recognise;
existing fields are not renamed or removed.

## `bay add <url>`

`bay add` clones a repository into the bay a command targets:

1. Validate the URL and derive the project's directory name from it.
2. Confirm the target is a live bay.
3. Create `<bay>/<name>` exclusively, so an existing directory or file at that
   path is an error that names the path.
4. Run `git clone <url> <bay>/<name>`.
5. If the clone fails, remove the directory this attempt created and report
   git's explanation. A retry is therefore not blocked by a partial clone.

The result is a full clone with `origin` set to the URL it was given and the
remote's default branch checked out. That is what lets two bays check out
`main` at the same time. No project setup is run, and submodules are not
initialised, since that is project setup.

A process killed while git is cloning cannot clean up after itself, so it can
leave the destination directory behind. The next `bay add` for that project
reports the collision, and removing the directory allows a retry.

### Accepted URLs

Only `https://`, `ssh://`, and the scp-like `[user@]host:path` form are
accepted. Git's other transports are rejected, including `file://`, `git://`,
`http://`, and `ext::`. The `ext::` transport runs a command, and a local path
would clone whatever the caller can reach rather than a remote.

| URL | Project name |
|---|---|
| `https://github.com/owner/repo.git` | `repo` |
| `ssh://git@github.com:2222/owner/repo.git` | `repo` |
| `git@github.com:owner/repo.git` | `repo` |
| `git@github.com:group/subgroup/repo.git` | `repo` |

The name is the last path segment with a trailing `.git` removed. It must be a
single directory name, so a name that is empty, is `.` or `..`, or begins with
a dot is rejected before anything is cloned. Two repositories with the same
name collide even when they come from different owners, and adding the second
is an error.

### Output

```console
$ bay add git@github.com:owner/repo.git fix-retry
✓ Added project repo to ~/workbays/fix-retry/repo
```

`--json` prints the same project for tools:

```json
{
  "path": "/home/woba/workbays/fix-retry/repo",
  "name": "repo",
  "url": "git@github.com:owner/repo.git"
}
```

`path` is absolute, rendered lossily when it is not valid UTF-8. `name` is the
project's directory name and `url` is the string it was cloned from. Fields may
be added, so consumers must ignore keys they do not recognise.

## `bay status [slug]`

`bay status` reports the bay a command targets and the manifest read from it.
It writes nothing.

```console
$ bay status fix-retry
✓ Bay fix-retry at ~/workbays/fix-retry, created 2026-11-16T05:12:34Z
warning: bay status does not yet check the bay's projects, so uncommitted, stashed, and unpushed work is not reported
```

`--json` prints the same bay for tools:

```json
{
  "path": "/home/woba/workbays/fix-retry",
  "version": 1,
  "slug": "fix-retry",
  "created_at": "2026-11-16T05:12:34Z"
}
```

`path` has the meaning it has in `bay create`'s output. `archived_at` is added
when the manifest records it, and the human line gains an archive date while
the warning on stderr stays as it is:

```console
$ bay status fix-retry
✓ Bay fix-retry at ~/workbays/fix-retry, created 2026-11-16T05:12:34Z, archived 2026-11-20T01:02:03Z
```

The warning goes to stderr in both forms, so the JSON on stdout stays
parseable, and it disappears when the safety check reports the bay's contents.

A manifest whose shape this binary can read is read whatever `version` it
records, so a field added by a later version does not make an older bay
unusable. When the version is not the one this binary writes, the bay is still
reported and the difference is noted on stderr. A manifest this binary cannot
read is reported against its version when that version is ahead of this binary,
because that needs a newer `bay` rather than a repaired manifest. Tolerance of
an unrecognised version is part of the
[manifest decision](../decisions/2026-11-16-locate-bays-by-a-manifest-in-each-bay.md).

What the bay's projects contain is not inspected yet, so `bay status` says
nothing about whether the bay is safe to archive.

## `bay close [slug]`

`bay close` archives the bay a command targets:

1. Confirm the target is a live bay and read its manifest.
2. Ask the status check whether closing would discard work. Without `--force`,
   refuse and change nothing when it would.
3. Create the archive directory if it is missing, and refuse if this bay's
   archive name is already taken.
4. Write the manifest with `archived_at` set.
5. Rename the bay into the archive.

```console
$ bay close fix-retry
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
warning: bay close does not yet check the bay's projects; the bay was archived without checking for uncommitted, stashed, or unpushed work
```

`--json` prints the archived bay for tools:

```json
{
  "path": "/home/woba/workbays/.archive/20261117T221412Z-fix-retry",
  "version": 1,
  "slug": "fix-retry",
  "created_at": "2026-11-17T22:14:07Z",
  "archived_at": "2026-11-17T22:14:12Z"
}
```

`path` is the bay's directory in the archive, not the directory it was in.
`archived_at` is the same moment the directory name records. The warning goes
to stderr in both forms. A manifest whose version is not the one this binary
writes is reported on stderr, as `bay status` reports it, because close
rewrites the manifest.

The final component of `path` is the archive date and the bay's name, which is
its live directory name. `slug` reports that same name, so it is the suffix of
`path` after the date.

The manifest is written before the rename, so a failure in the last step leaves
a live bay whose manifest records an archive date. Until it is closed again,
`bay status` reports that bay as archived, because it reports the manifest as
it stands. Repeating `bay close` rewrites the date and moves the bay, which is
the failure mode that costs least. The other order would leave an archived bay
with no archive date and nothing to fill it in.

Closing twice is not idempotent: the second attempt finds no bay at the live
path and reports that. Two closes running at the same time are not serialised,
so one moves the bay and the other reports a failure, with nothing lost. They
record their own archive dates, so if the two straddle a second boundary the
directory name of the move that won and the date in the manifest it moved can
differ by that second.

### The archive

An archived bay lives at `<root>/.archive/<YYYYMMDDTHHMMSSZ>-<name>`, where the
name is the bay's live directory name. The archive is nested inside the
workbays root so that closing is a rename on one filesystem rather than a copy,
and so that one setting configures both. The archive is a dotfile, so a scan of
the root for live bays excludes it.

The timestamp is UTC to the second, written so that lexical order is
chronological, which is what retention will read. The archive date is the only
part of the name `bay` chooses: the rest is the live directory name, whatever
it is, so nothing inside a bay can decide where that bay moves. `archived_at`
in the manifest is the record of when the bay was archived; the directory name
is a convenience for sorting and collision avoidance. See
[Archive bays inside the workbays root](../decisions/2026-11-17-archive-bays-inside-the-workbays-root.md)
and [Name bays by their directory](../decisions/2026-11-18-name-bays-by-their-directory.md).

A symbolic link at `.archive` is followed, so the archive may be a directory
reached through a link, which is how the root itself may be set up. An archive
on another filesystem fails at the rename. A bay whose directory name leaves no
room for the archive date in an archive name fails earlier, when the
destination is checked, so its manifest is not touched. Either way the bay
stays live.

### Refusing, and `--force`

The decision comes from the status check, not from `bay close` re-testing the
bay, so the two cannot disagree. Today the check reports every bay as safe to
close, because it does not read the bay's contents at all, and `bay close` says
so on stderr. When the scan lands, a refusal will report what it found, and
`--force` will archive anyway after reporting what it discarded.

### A working directory inside the bay

A bay is archived by renaming its directory, so a shell or agent whose working
directory is inside it keeps that directory, now below the archive, and
everything it writes lands there. `bay close` warns when it leaves the caller
behind, and the caller has to leave by hand. Moving the caller's shell would
need a wrapper installed in the shell, which is deferred.

## Deferred

These are deliberately absent until something needs them:

- **Cloning from a store and project setup.** `bay add` currently clones from
  the URL it is given and runs no setup. Cloning from a local store of pristine
  checkouts, and running a project's setup, are not implemented. Nothing about
  the project list is stored in the manifest.
- **Status scanning.** `bay status` will scan the bay for uncommitted files,
  stashes, branches with commits on no remote, and detached commits, and will
  report directories in the root that are not bays. Until then it checks only
  that the bay it targets exists and reads its manifest, and `bay close`
  archives whatever it is given.
- **Archive retention.** What purges an archive, and after how long, is not
  decided. The directory names are written to make it a lexical comparison.
- **Restoring an archived bay.** Bringing a bay back out of the archive means
  reversing the rename, and no command does it yet. A bay restored by hand
  keeps its archive date until it is closed again.
- **Archived bays as targets.** Recognising an archived bay as the bay a
  command targets, including from a path that is not the configured root. A
  command that reports one will decode the bay's name from the archive
  directory name.
- **Moving the caller.** `bay close` cannot change the working directory of the
  process that ran it. Doing so needs a shell function installed in the user's
  shell that reads the target directory from the binary, as worktrunk does.
- **Per-bay files beyond the manifest**, such as agent instructions or sandbox
  configuration, when the features that read them land.
