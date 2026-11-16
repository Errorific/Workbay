# Bays

A bay is the directory that holds one task's work. It contains the task's
manifest and, as the task grows, the projects it touches. This document covers
where bays live, what the manifest holds, and how `bay create` makes one.
Adding a project (`bay add`), checking a bay for unsafe work (`bay status`),
and archiving it (`bay close`) are described with the commands that implement
them.

For why a bay holds a manifest rather than being recorded in an index, see
[Locate bays by a manifest inside each bay](../decisions/2026-11-16-locate-bays-by-a-manifest-in-each-bay.md).

## Where bays live

Every bay lives in a workbays root. The root is the `workbays_root` setting in
the [user configuration](configuration.md), and it defaults to `~/workbays`.

| Condition | Root |
|---|---|
| `workbays_root` is set and absolute | That path |
| `workbays_root` is set with a leading `~` and `HOME` is an absolute path | That path, with `~` expanded |
| `workbays_root` is set with a leading `~` and `HOME` is empty or relative | Kept as written; `bay create` fails until `HOME` is absolute |
| `workbays_root` is unset and `HOME` is an absolute path | `~/workbays` |
| `workbays_root` is unset and `HOME` is empty or relative | `~/workbays`, unexpanded; `bay create` fails until `HOME` is absolute |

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

## Deferred

These are deliberately absent until the commands that need them arrive:

- **Projects.** `bay add` will clone a project from the store into the bay.
  Nothing about the project list is stored in the manifest.
- **Status.** `bay status` will scan the bay for uncommitted files, stashes,
  branches with commits on no remote, and detached commits, and will report
  directories in the root that are not bays.
- **Archiving.** `bay close` will move a bay out of the root. The archive's
  location, naming, and retention are decided with that command.
- **Per-bay files beyond the manifest**, such as agent instructions or sandbox
  configuration, when the features that read them land.
