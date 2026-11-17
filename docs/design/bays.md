# Bays

A bay is the directory that holds one task's work. It contains the task's
manifest and, as the task grows, the projects it touches. This document covers
where bays live, what the manifest holds, how a command targets a bay, and how
`bay create` and `bay status` work. Adding a project (`bay add`) and archiving
the bay (`bay close`) are described with the commands that implement them.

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
  "slug": "fix-retry",
  "created_at": "2026-11-16T05:12:34Z"
}
```

| Field | Type | Meaning |
|---|---|---|
| `version` | integer | Version of the manifest format, currently `1` |
| `slug` | string | The task's name. It need not match the directory name once archived |
| `created_at` | string | When the bay was created, as RFC 3339 in UTC to the second |
| `archived_at` | string, optional | When the bay was archived. Absent while the bay is live |

Only facts that cannot be derived from the disk are stored. The projects a bay
holds, the files that are not in any project, uncommitted changes, stashes, and
branches with commits on no remote are all read from the bay when they are
needed. A stored copy would be a second answer to a question the disk already
answers, and the copy is the one that goes stale.

The manifest is written atomically: a temporary file in the bay, synced, then
renamed over `workbay.json`, then the directory itself is synced. An
interrupted write therefore leaves either the whole previous manifest or the
whole new one, never a truncated one.

`version` identifies the manifest's shape. Workbay is pre-release, so the
format can still change; a change that an existing manifest cannot be read
under bumps `version`.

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
directory. `bay status` follows this rule, and `bay add` and `bay close` will.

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
`../elsewhere` from naming a directory outside the root.

An archived bay is not the bay a command targets, wherever the archive turns out
to live, so a command run inside one reports an error rather than acting on it.
Recognising an archived bay as a target is deferred until `bay close` settles
where the archive lives.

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

Names are rejected rather than normalised, so the slug in the manifest is
always what was typed. Lowercase is required because a slug becomes a directory
name, an archive name, and someday part of a git ref, and because a
case-insensitive filesystem would let two bays with names differing only in
case collide.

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

`path` is absolute, rendered lossily when it is not valid UTF-8. The other
fields are the manifest's, with the same meaning. Fields may be added, so
consumers must ignore keys they do not recognise; existing fields are not
renamed or removed.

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

## Deferred

These are deliberately absent until the commands that need them arrive:

- **Projects.** `bay add` will clone a project from the store into the bay.
  Nothing about the project list is stored in the manifest.
- **Status scanning.** `bay status` will scan the bay for uncommitted files,
  stashes, branches with commits on no remote, and detached commits, and will
  report directories in the root that are not bays. Until then it checks only
  that the bay it targets exists and reads its manifest.
- **Archiving.** `bay close` will archive a bay. The archive's location,
  naming, and retention are decided with that command.
- **Archived bays as targets.** Recognising an archived bay as the bay a
  command targets, including from a path that is not the configured root.
- **Per-bay files beyond the manifest**, such as agent instructions or sandbox
  configuration, when the features that read them land.
