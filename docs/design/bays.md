# Bays

A bay is the directory that holds one task's work. It contains the task's
manifest, its agent instructions, and, as the task grows, the projects it
touches. This document covers where bays live, what the manifest holds, how a
command targets a bay, and how `bay create`, `bay add`, `bay projects`,
`bay libraries update`, `bay list`, `bay cd`, `bay status`, `bay summary`,
`bay description`, `bay close`, `bay restore` and `bay prune` work.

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
  "created_at": "2026-11-16T05:12:34Z",
  "summary": "Retry failed invoice imports",
  "description": "Investigate the retry path and add coverage."
}
```

| Field | Type | Meaning |
|---|---|---|
| `version` | integer | Version of the manifest format, currently `1` |
| `created_at` | string | When the bay was created, as RFC 3339 in UTC to the second |
| `summary` | string, optional | A short single-line description of the bay's purpose |
| `description` | string, optional | A longer free-form description of the bay |
| `archived_at` | string, optional | When the bay was archived. Absent while the bay is live, except after a failed move, until the bay is closed again |

`summary` and `description` are omitted when unset. `summary` is trimmed, is
single line, contains no control characters or Unicode line or paragraph
separators, and is at most 180 Unicode characters. `description` is trimmed,
keeps newlines and tabs, and rejects other control characters. Both are set
through `bay summary` and `bay description` or when creating a bay, not by
hand; a hand-edited value that is empty, untrimmed, too long, or contains a
disallowed character is reported as a warning while the manifest remains
readable. Readers expose trimmed values and treat whitespace-only values as
unset. Fields may be added without changing `version`, and older binaries
preserve fields they do not know.

The bay's name is the name of its directory. Nothing stores it, so a rename is
a rename: every command reports and archives the bay under the name the
directory has. See
[Name bays by their directory](../decisions/2026-11-18-name-bays-by-their-directory.md).

Only facts that cannot be derived from the disk are stored. The bay's name,
the projects a bay holds, uncommitted changes, branches with commits on no
remote, and whether a project's `HEAD` is detached are all read from the bay
when they are needed. A stored copy would be a second answer to a question the
disk already answers, and the copy is the one that goes stale. The summary and
description are stored because they are intent, not something the disk can
answer. See
[Record bay purpose as a summary and description](../decisions/2026-12-26-record-bay-purpose-as-summary-and-description.md).

The manifest is written atomically: a temporary file in the bay, synced, then
renamed over `workbay.json`, then the directory itself is synced. An
interrupted write therefore leaves either the whole previous manifest or the
whole new one, never a truncated one.

Manifest mutations are serialised by an exclusive advisory lock on
`.workbay.lock` in the bay root. The sidecar is created on first use, including
during `bay create`, is recreated if removed, and is never unlinked, because an
unlinked lock file would let concurrent writers lock different inodes. A
writer waits up to 30 seconds for the lock, re-reads the manifest under it, and
verifies that the bay path still names the same directory, since another
command may have closed or restored the bay while it waited. `bay close` and
`bay restore` hold the lock through the manifest write and directory rename.
Readers do not lock; the atomic rename already exposes a complete manifest.
The lock file moves with the bay and is removed with an archived bay on prune.
See
[Serialize manifest writes with a sidecar lock](../decisions/2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md).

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
into it. An explicit slug that names an existing path is refused for the same
reason, and a generated name that collides is replaced with another.

A bay is a real directory holding a real file. A symbolic link is not a bay,
even when it points at one, and a manifest that is not a regular file does not
make one. A bay is archived by renaming its directory, so following a link
would move the link and leave the bay's contents where they are. The root
itself may be reached through a symbolic link, which is how a root on another
volume is usually set up: it is the bay's own path and its manifest that must
be real.

## Targeting a bay

A command that acts on one existing bay targets the bay that holds the working
directory by default. `bay add`, `bay status`, `bay close`, `bay summary` and
`bay description` take an optional `--bay <slug>` to target `<root>/<slug>`
instead. A positional slug is not accepted by those commands. `bay cd <slug>`
takes a required positional slug: moving to the bay the working directory is
already in is not something worth asking for.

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
the root; only `bay create` does that. A slug given on the command line is
validated exactly as `bay create` validates one, which also stops a value such as
`../elsewhere` from naming a directory outside the root. A bay renamed by hand
to a name outside that grammar therefore cannot be named on the command line;
it is reached by the working directory instead.

An archived bay is not the bay a command targets, wherever the archive turns out
to live, so a command run inside one reports an error rather than acting on it.
`bay restore` is the command that takes an archive entry's name instead, and it
is how an archived bay comes back. Recognising an archived bay as a target is
deferred until something needs it; the archive's location is settled in
[Archive bays inside the workbays root](../decisions/2026-11-17-archive-bays-inside-the-workbays-root.md).

## `bay create [slug] [--summary <text>] [--description <text>]`

`bay create` creates the bay directory, its agent instructions, and its
manifest:

1. Validate the slug when one is given, and validate `--summary` and
   `--description` when given, before anything is written. A name that could
   not be a single safe directory name is rejected. `--description -` reads
   the description from stdin. When the slug is omitted, generate one as
   described under [Generated slugs](#generated-slugs).
2. Resolve the workbays root from the configuration and create it if it is
   missing.
3. Create `<root>/<slug>` exclusively, so an existing directory or file is an
   error that names the path. A generated slug that collides instead causes
   another name to be generated.
4. Write `AGENTS.md`.
5. Create `.workbay.lock` if needed and write the manifest, including any
   supplied summary or description.

When the shell should follow the bay into existence, a directive is written
last, after the success line, as described under [Moving the
shell](#moving-the-shell).

The manifest is written last of the bay's contents, so a failure or a crash
before it leaves a directory that `bay` does not treat as a bay. If any of the
contents cannot be written the directory is removed again, so a failed attempt
does not block the next one. A process killed before the manifest is written can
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

### Generated slugs

When no slug is given, `bay create` generates one from three random words joined
by hyphens, drawn from the small English word lists bundled with the `petname`
crate. Each word is 3 to 7 lowercase ASCII letters. The source lists are
adjectives, adverbs, and nouns, and they share no words, so the three words in
a generated slug are always distinct. The longest generated slug is 23
characters: three 7-letter words and two hyphens.

A generated slug is only required to be unique among the live paths in the
workbays root. Creation still creates the directory exclusively, so an existing
bay, stray directory, or file at that path makes `bay create` generate another
name and try again, up to 32 attempts. Exhausting the attempts creates nothing
and reports an error. Archived bays are not consulted, because their archive
names carry a date and cannot collide with a live slug.

An explicit slug keeps the existing behavior: a path that already exists is an
error naming that path, and the 64-character limit allows a descriptive name
longer than a generated one. See
[Generate bay names from random words](../decisions/2026-12-15-generate-bay-names-from-random-words.md).

### Output

```console
$ bay create fix-retry
✓ Created bay fix-retry at ~/workbays/fix-retry
```

With no slug, the output names the generated bay in the same form:

```console
$ bay create
✓ Created bay oddly-calm-dog at ~/workbays/oddly-calm-dog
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
and `archived_at` are the manifest's. `summary` and `description` are included
when set and omitted otherwise. `slug` is the bay's name, which is the name of
its directory, and it is rendered lossily the same way `path` is. Fields may be
added, so consumers must ignore keys they do not recognise; existing fields are
not renamed or removed.

### Moving the shell

`bay create` moves the shell into the new bay when the `cd_after_create`
setting is true, or when `--cd` is given, and not otherwise. `--no-cd` keeps
the shell where it is even when the setting is true. Giving both flags is a
malformed command and is refused before the bay is created, so a run either
asks for the move, declines it, or leaves the decision to the configuration.

The default is to stay put, so an unconfigured `bay create` changes nothing
about the shell.

The move is the directive `bay cd` uses. The directive is written after the
bay exists, so a run that cannot move the shell still creates the bay and
still prints its success line: without the shell integration there is no shell
to move, so the command warns and succeeds rather than failing and leaving the
caller unsure whether the bay was created:

```console
$ bay create fix-retry --cd
✓ Created bay fix-retry at ~/workbays/fix-retry
warning: created bay fix-retry at ~/workbays/fix-retry, but the shell did not change directory: BAY_DIRECTIVE_FILE is unset or names no usable file; install the shell integration with the line printed by bay shell init zsh, which needs a temporary file it can create
```

The warning names the bay so that a reader who sees only stderr, as an agent or
a script capturing one stream does, still knows the bay exists. A directive file
that the run cannot write is warned about the same way. `--json` output is
unchanged by any of this: the record is for a tool, which has no shell to move,
and the directive is a separate channel.

### Agent instructions

`bay create` writes `AGENTS.md` into the bay root. It primes an agent that
starts there: that the directory is a workbay, where notes and scratch output
belong, that the project checkouts are separate from that scratch space, that a
project's own instructions apply inside it, that the agent should load the
`working-in-a-bay` skill with `bay skills get working-in-a-bay` before adding
projects, that the `workbay` skill covers the commands used to operate a bay,
and that `workbay-admin` covers setup and maintenance.

The text is one embedded asset and does not name the bay, so it is the same in
every bay. It is written before the manifest, which is the point at which the
directory becomes a bay. The skills themselves are not copied into the bay. Bays
created before this change, and bays restored from archives created before it,
have no `AGENTS.md`; nothing backfills them yet. See
[Agent guidance](agent-guidance.md) for the skills, installation, and version
checks.

## `bay summary [--bay <slug>]`

`bay summary` reads or updates the bay's short single-line summary.

```console
$ bay summary --bay fix-retry
Retry failed invoice imports

$ bay summary set "Retry failed invoice imports" --bay fix-retry
✓ Set summary for bay fix-retry

$ bay summary clear --bay fix-retry
✓ Cleared summary for bay fix-retry
```

- `bay summary` prints the stored summary as bare text and exits nonzero with a
  message on stderr when it is unset.
- `bay summary set [TEXT]` stores the argument, or reads stdin when no argument
  is given. With a terminal on stdin and no argument it errors rather than
  waiting for input.
- Surrounding whitespace is trimmed before storing. Empty input is rejected;
  use `clear`. The stored value rejects control characters and Unicode line or
  paragraph separators, and is limited to 180 Unicode characters.
- `bay summary clear` is idempotent and succeeds when no summary is set.
- `--json` on any form prints the shared bay record. `summary` is present when
  set and omitted when unset; an unset getter still fails and prints no stdout.

## `bay description [--bay <slug>]`

`bay description` reads or updates the bay's longer free-form description.

```console
$ bay description set --bay fix-retry <<'EOF'
Investigate the retry path after a provider timeout.
Add a regression test for the duplicate charge case.
EOF
✓ Set description for bay fix-retry

$ bay description --bay fix-retry
Investigate the retry path after a provider timeout.
Add a regression test for the duplicate charge case.

$ bay description clear --bay fix-retry
✓ Cleared description for bay fix-retry
```

The rules match `bay summary`: a bare getter errors when unset, `set` accepts
an argument or reads stdin, surrounding whitespace is trimmed, and `clear` is
idempotent. The description has no length limit, keeps newlines and tabs, and
rejects other control characters. `--json` prints the shared bay record with
`description` present when set and omitted when unset. `bay create` also
accepts `--description -` to read the initial description from stdin.

Both commands target the current bay unless `--bay` names another live bay.
They mutate the manifest under the `.workbay.lock` sidecar described under
[The manifest](#the-manifest).

## `bay add <url|name> [--bay <slug>]`

`bay add` puts a project into the bay it targets. The argument is a
repository URL when it is written as one, and the name of a project in one of
the configured libraries otherwise. A value is written as a URL when it contains
`://`, begins with a transport helper prefix such as `ext::`, or has the scp-like
`host:path` shape; everything else is a project name. One consequence is that a
directory whose name reads as a URL, such as `foo:bar` or `foo::bar`, cannot be
added by name, because the value is classified as a URL rather than a project
name. Either way the project is created at `<bay>/<name>`,
exclusively, so an existing directory or file at that path is an error that
names the path. A process killed mid-way can leave that directory behind; the
next `bay add` reports the collision, and removing the directory allows a retry.

No project setup is run, so submodules are not initialised and dependencies are
not installed. That is left to the project's own instructions.

### Adding by URL

1. Validate the URL and derive the project's directory name from it.
2. Confirm the target is a live bay.
3. Create `<bay>/<name>` exclusively.
4. Run `git clone <url> <bay>/<name>`.
5. If the clone fails, remove the directory this attempt created and report
   git's explanation. A retry is therefore not blocked by a partial clone.

The result is a full clone with `origin` set to the URL it was given and the
remote's default branch checked out. That is what lets two bays check out
`main` at the same time.

### Adding by name

A name is looked up in the project libraries: the directories listed under
`project_library` in the [configuration](configuration.md), searched in the
order they are written. Each is a library, a directory of project checkouts, and
only its immediate children are considered, so a library is never a tree to
search. A library is read the same way whether it is a working area or kept
pristine by other tooling. The first library holding a repository of that name
wins, and a directory that does not exist is skipped rather than reported.

A candidate counts only when git agrees it is the top of its own checkout:
`git rev-parse --show-toplevel` resolves to the candidate, `git rev-parse
--absolute-git-dir` resolves to `<candidate>/.git`, and that is a real
directory. A worktree fails this, because its git directory belongs to another
checkout, as does a submodule, a bare repository, a checkout whose `.git` is a
symbolic link, and a directory that merely sits inside a checkout. A plain
directory is not a project.

The project is then copied rather than cloned:

1. Refuse a source that is in the middle of an operation. `index.lock`,
   `shallow.lock`, `gc.pid`, `rebase-merge`, `rebase-apply`, `MERGE_HEAD`,
   `CHERRY_PICK_HEAD`, `REVERT_HEAD`, and `BISECT_LOG` are checked before
   anything is created.
2. Refuse a source with no commits, for the same reason.
3. Refuse a source that keeps git state outside itself, which is any entry of
   its git directory other than `hooks` being a link, because the copy would
   share it with the source.
4. Copy `.git` and every top-level entry that holds a tracked file, sharing file
   data with the source where the filesystem supports copy-on-write. Ignored,
   cached, and untracked entries are not copied, which is what keeps the copy
   cheap and the bay clean.
5. Confirm the copy is its own repository. Git finds a repository by walking up
   from the working directory, so a copy that lost its `.git` would otherwise
   have the steps below run against whatever repository encloses the bay.
6. Drop the copied worktree registrations, including those of submodules. A
   linked worktree keeps absolute paths into the source in
   `<git dir>/worktrees`, which would make `git worktree list` in the bay name
   checkouts outside it. `git worktree prune` keeps them while those checkouts
   still exist, so the directory is removed.
7. Switch to the project's default branch, discarding tracked modifications,
   with the repository's hooks disabled and submodules left alone. When
   `origin` has a ref for that branch, the copy's local branch starts at the
   remote-tracking commit instead of the source's local branch; otherwise it
   uses the local branch copied from the source. The copy carries the source's
   hooks, and `switch` and `update-ref` run them, so a hook installed for the
   source could abort the copy. It also carries `submodule.recurse`, which
   would make the switch update submodules, possibly over the network, and
   would hide one that disagrees with the branch. The hooks stay in the copy
   and run normally afterwards.
8. Delete the source's other local branches, any stash, and the reflogs that
   would reference them.
9. Clean anything untracked left inside the entries that were copied, including
   inside submodules, which `git clean` in the parent does not reach.
10. Add a `local` remote pointing at the checkout the project came from, so a
    branch dropped from the copy can be fetched back on purpose. `origin` keeps
    whatever the source had, which may be nothing. When `local` is the copy's
    only remote, its branches are fetched once and the branch its `HEAD` names
    is recorded, so the copy knows what the source held and what to compare a
    branch against. See
    [when a branch counts as stored](#when-a-branch-counts-as-stored).
11. Confirm the tree is clean before reporting success, with the flags that make
    the check independent of the copied configuration.

One leftover is refused rather than removed: an untracked nested repository
inside a tracked directory, at any depth. `git clean` will not delete a nested
repository, because it is somebody's checkout rather than junk, so the add
stops and names the path, saying to remove it from the source or ignore it. The
alternative, deepening the clean to delete it, would destroy work that the bay
never had. A submodule is refused in the same way when it is at a different
commit than the default branch records, or when it holds a repository the clean
cannot remove: switching branches does not update submodules, and the add will
not leave one that disagrees with the branch.

The default branch is `refs/remotes/origin/HEAD` when the branch it names exists
locally or on `origin`, then local `main`, then local `master`, and otherwise an
error. Nothing consults the remote, so this reads what the checkout already
knows, and a stale record falls through to the fallbacks.

When `origin` has a ref for the chosen branch, the copy's local branch is reset
to that remote-tracking commit, not the source's local commit. The source may
be behind, ahead, dirty, or diverged from its remote; the bay starts from what
the library last fetched. Unpushed local commits stay in the source and can be
fetched into the bay from its `local` remote. When `origin` has no such ref, the
branch is taken from the local checkout as before. See
[Copy added projects from the remote default branch](../decisions/2026-12-21-copy-added-projects-from-the-remote-default-branch.md).

Dropping the inherited branches matters because they belong to whatever was
being done in that checkout. Kept, they would present another task's work as the
bay's own. They are only dropped from the copy: the source checkout still holds
them, which is where to recover one from. `local` points there so that bringing
one into the bay is deliberate, with `git fetch local` and then checking out
`local/<branch>`. In a project that has a remote of its own, `local` is left
out of the answer about what is stored, so a branch taken from it is reported as
one with commits on no remote. In a project whose only remote is `local`, the
check counts against that checkout, so what it holds is stored and anything else
is reported.

Because the copy is taken from the checkout's files rather than through git, it
has no consistency guarantee beyond the refusal above. A destination filesystem
without copy-on-write silently degrades to a full copy: `cp -c` on macOS and
`cp --reflink=auto` elsewhere both fall back by themselves.

### Accepted URLs

Only `https://`, `ssh://`, and the scp-like `[user@]host:path` form are
accepted. Git's other transports are rejected, including `file://`, `git://`,
`http://`, and `ext::`. The `ext::` transport runs a command, and a local path
would clone whatever the caller can reach rather than a remote. A local project
is added by name instead, so its remote is recovered from the checkout.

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
is an error. A name given on the command line follows the same rule.

### Output

```console
$ bay add git@github.com:owner/repo.git --bay fix-retry
✓ Added project repo to ~/workbays/fix-retry/repo from git@github.com:owner/repo.git
```

```console
$ bay add daily-note-calendar --bay fix-retry
✓ Added project daily-note-calendar to ~/workbays/fix-retry/daily-note-calendar from ~/src/daily-note-calendar
```

A source with no remote to push to is still added, with a warning on stderr:

```console
$ bay add cadence-journal --bay fix-retry
✓ Added project cadence-journal to ~/workbays/fix-retry/cadence-journal from ~/src/cadence-journal
warning: ~/src/cadence-journal has no remote, so the project's only remote is the checkout it came from
```

Such a project's only remote is `local`, pointing at the checkout it came from,
so `bay add` fetches that remote once and records the branch the checkout's
`HEAD` names. The copy therefore starts with references to what the source held
rather than with none, which is what lets `bay status` tell stored work from work
that exists only in the bay. Nothing else fetches, and a source that has a
remote of its own is not fetched at all.

`--json` prints the same project for tools:

```json
{
  "path": "/home/woba/workbays/fix-retry/daily-note-calendar",
  "name": "daily-note-calendar",
  "url": "git@github.com:bartkessels/daily-note-calendar.git",
  "source": "/home/woba/src/daily-note-calendar"
}
```

`path` is absolute, rendered lossily when it is not valid UTF-8. `name` is the
project's directory name. `url` is the URL the project's `origin` remote points
at, and is null when it has none. `source` is the checkout the project was
copied from, and is null when it was cloned from a URL. Fields may be added, so
consumers must ignore keys they do not recognise.

## `bay projects`

`bay projects` lists the projects in the configured project libraries, with the
checkout path each is stored at. It takes no arguments and targets no bay. It
reads the configuration and the libraries and runs no command that changes a
checkout.

Each library is read in the order it is written, and only its immediate children
are considered. A library path configured more than once as the same path is
read only at its first position, so the checkouts under it are not listed twice.
An entry counts only when it passes the same checkout check `bay add` uses: it is
a real directory whose `.git` is a real directory, whose git state is its own,
and whose name passes the same project-name validation. A checkout whose name
`bay add` would classify as a URL, such as `foo:bar` or `foo::bar`, still passes
that validation and is listed, even though `bay add` reads the value as a URL
and cannot add that checkout by name. A missing library is skipped, while a
library that exists but cannot be read is an error naming its path. Entries that
are not projects are not listed.

Projects are ordered by name and then by library order. Every matching checkout
stays in the listing: when a later library holds a checkout with the same name,
it is marked as shadowed by the earlier library's checkout, which `bay add` uses
when it resolves that name. The unshadowed entry is the first one.

### Output

```console
$ bay projects
  Name   Path
  alpha  ~/src/alpha
  beta   ~/src/beta
  beta   ~/alt/beta (shadowed by ~/src/beta)

3 projects
```

When no library is configured or no project is found, the output is one line:
`No projects in the configured project libraries`. The summary counts every
listed project, including shadowed ones.

### JSON

`--json` prints the same projects for tools:

```json
{
  "projects": [
    {
      "name": "alpha",
      "path": "/home/woba/src/alpha"
    },
    {
      "name": "beta",
      "path": "/home/woba/src/beta"
    },
    {
      "name": "beta",
      "path": "/home/woba/alt/beta",
      "shadowed_by": "/home/woba/src/beta"
    }
  ]
}
```

`name` is the project's directory name. `path` is the absolute checkout path in
the library, rendered lossily when it is not valid UTF-8. `shadowed_by` is
present only on a shadowed entry and holds the path of the earlier library's
checkout that `bay add` uses. An empty listing is `{"projects": []}`. Fields may
be added, so consumers must ignore keys they do not recognise.

## `bay libraries update [--library <path>] [--threads <N>] [--continue-on-failure]`

`bay libraries update` refreshes the projects in the configured project
libraries. The name is plural because its default covers every configured
library. It is the only command that writes to a library. It discovers
projects the same way `bay projects` does: immediate children that pass the
same checkout check, ordered by name and then library order, including
checkouts shadowed by an earlier library. Missing libraries are skipped and an
unreadable library is an error. A library directory configured more than once,
including through a symlink alias to the same physical directory, is read once
at its first configured path, so each checkout is listed and updated once.
Discovery is sequential. Updates run in parallel on a bounded worker pool of at
most `library_update_threads` threads (default 5), touching each distinct
checkout once.

`--library <path>` restricts the run to configured libraries. The value accepts
the same path syntax as a configuration path, so a leading `~` expands, and may
be repeated; the selected libraries keep the order the configuration lists
them in. A path that is not configured is an error rather than an empty run. No
libraries configured, or none holding a project, reports
`No projects in the configured project libraries`.

`--threads <N>` overrides `library_update_threads` for one run and must be a
positive integer. `--continue-on-failure` disables the failure threshold abort
for one run.

Each project is updated independently and contributes one result:

- A project with no `origin` remote is skipped, because there is nothing to
  fetch from.
- `origin` is always fetched first, before any branch is considered. A fetch
  failure fails that project and the run continues with the rest until the
  failure threshold is reached.
- The default branch is resolved the same way the copy for `bay add` resolves
  it. If `origin` has no ref for that branch, or the checkout has no local
  branch of that name, the fetch stands and the project is reported as fetched
  only.
- A local default branch already at the remote-tracking commit is up to date.
- A local default branch ahead of or diverged from `origin` is left alone and
  reported as fetched only, with which of those it is.
- A local default branch behind `origin` is fast-forwarded when safe. If the
  project is in the middle of an operation, the default branch is checked out
  with changes or untracked files, or the fast-forward would overwrite ignored
  or untracked files, only the fetch is kept and the reason is reported. If another branch
  or a detached `HEAD` is checked out, only the local default ref moves, leaving
  that checkout untouched, unless another worktree has the default branch
  checked out. If the default branch is checked out cleanly, the working tree
  is fast-forwarded too.

Fast-forwards never switch branches, stash, clean, or rebase. Fetching and
fast-forwarding run with hooks disabled and submodule recursion off, and
fast-forwards also leave autostash off. Update does not update submodules, so a
fast-forward that changes a submodule pointer leaves the submodule checkout
where it was until it is updated separately. Ignored and untracked files are
not overwritten; a fast-forward that would collide with one is skipped as
fetched only. A library whose projects carry local commits or a dirty default
branch is therefore fetched without those local branches moving.

### Failure threshold and abort

A run counts cumulative touched projects whose status is `failed`.
`updated`, `up_to_date`, `fetched`, and `skipped` are normal results and do not
count. `library_update_failure_threshold` defaults to 4 and must be a positive
whole number. When the failure count reaches the threshold, no fresh projects
start, in-flight workers finish and report their results, and untouched
projects are left out of `projects`. The same threshold behavior applies
regardless of thread count. `--continue-on-failure` disables the abort for one
run, so every project is attempted and failures use the existing exit behavior.

An aborted run prints the touched project lines and summary, exits nonzero, and
reports on stderr the threshold that triggered the abort and the number of
projects not attempted, as in
`bay: update aborted after 4 failures; 3 projects not attempted`.
In-flight failures can raise the touched failed count above the threshold; the
human summary and JSON `failed_count` keep the actual touched count. Untouched
projects are not reported in `projects`. A run that is not aborted keeps the
existing `bay: update failed for <failed> of <total> projects` error after a
partial failure.

### Output

One line reports each touched project as it finishes, in completion order,
followed by a summary whose counts cover touched projects:

```console
$ bay libraries update
✓ alpha updated (main)
✓ beta already up to date (main)
- gamma fetched; main not updated: the working tree has changes
- delta skipped: no origin remote
4 projects: 1 updated, 1 up to date, 1 fetched only, 1 skipped
```

A skipped project names the reason (`no origin remote`), and a failed project
names git's explanation. The summary counts projects in each result, omitting
zero counts.

A fetch or update failure does not stop the run by itself: touched projects are
reported and the report and summary are printed before the command exits
nonzero with `bay: update failed for <failed> of <total> projects` on stderr, or
with the abort message above when the failure threshold stopped fresh starts.
Updated, up to date, fetched-only, and skipped projects all exit 0.
Configuration and argument errors, such as an unconfigured `--library` path,
print nothing to stdout.

### JSON

`--json` prints the same results as a `projects` array:

```json
{
  "projects": [
    {
      "name": "alpha",
      "path": "/home/woba/src/alpha",
      "branch": "main",
      "status": "updated"
    },
    {
      "name": "gamma",
      "path": "/home/woba/src/gamma",
      "branch": "main",
      "status": "fetched",
      "reason": "the working tree has changes"
    },
    {
      "name": "delta",
      "path": "/home/woba/other/delta",
      "status": "skipped",
      "reason": "no origin remote"
    }
  ],
  "failed_count": 0,
  "failed_projects": [],
  "aborted": false,
  "not_attempted": 0
}
```

`projects` holds touched projects in discovery order, name and then library
order, even when human lines finish in another order. `name` is the project's
directory name. `path` is the absolute checkout path, rendered lossily when it
is not valid UTF-8. `branch` is present when the default branch was resolved.
`status` is one of `updated`, `up_to_date`, `fetched`, `skipped`, or `failed`.
`reason` is present for fetched, skipped, and failed projects. `failed_count`
is the actual number of failed projects among touched ones, which in-flight
workers can raise above the abort threshold, and `failed_projects` lists each
with `name`, `path`, and `reason` when present. `aborted` says whether the run
reached the failure threshold and stopped scheduling, and `not_attempted` is
how many discovered projects were never started. All five fields are present
on every update report, including an empty one. Fields may be added, so
consumers must ignore keys they do not recognise. A partial failure still
prints this report before the nonzero exit. See
[Update project libraries from their remotes](../decisions/2026-12-21-update-project-libraries-from-their-remotes.md)
and [Update project libraries in parallel with a failure threshold](../decisions/2026-12-27-update-project-libraries-in-parallel-with-a-failure-threshold.md).

## `bay list [--archived]`

`bay list` reports the bays that exist, so a bay can be found without already
knowing its name. It reads directory entries and manifests and nothing else: it
runs no git command, reports no project status, and creates neither the root nor
the archive. A missing root and a missing archive are both empty listings.

The listing covers one location at a time. Without flags it is the bays directly
in the workbays root; `--archived` is the entries in `.archive` instead. Both use
the rules every command finds a bay by: a real directory holding a real
`workbay.json`. A symbolic link is not a bay, and a file is not listed. Live
discovery skips `.archive` by name, which keeps the archive out of the live list;
other dot-directories are discovered like any other, because a bay renamed by
hand keeps its name and a restored entry can carry a dot name. A dot directory
that is not a bay, such as `.git` in a root that is also a working tree, warns
like any other non-bay directory.

An entry that is not a bay does not fail the listing. It is reported on stderr
with the reason, so one stray directory cannot hide the bays beside it. An
archived entry does not need to carry an archive date in its name: an entry
moved into the archive by hand is listed under its whole name, and that is the
name `bay restore` takes.

Bays are listed in directory-name order. Live names therefore sort
alphabetically, and archive names sort chronologically because each starts with
its archive date.

### Output

```console
$ bay list
  Name            Created     Summary
@ fix-retry       2026-12-01  Retry failed invoice imports
  invoice-import  2026-12-01  -

2 bays in ~/workbays
```

In a live listing, `@` marks the bay that holds the working directory, so the
row is the bay a command run from here would target. In an archived listing it
marks the entry that holds the working directory, which no command targets;
`bay restore` is how that entry comes back. The other rows are marked with a
space. The date is the bay's creation date in UTC, to the day.

The Summary column shows the bay's `summary`. When it has no summary, it shows
the stripped first line of its `description`; when it has neither, it shows
`-`. For display, any line break ends the line, remaining control characters
become spaces, and the value is truncated to 60 characters with `...`.
Archived listings show summaries too.

`--archived` reports the archive instead. Each row's name is the archive
directory's name, including the date, which is exactly the argument
`bay restore` takes. The date column repeats the archive date in readable form.

```console
$ bay list --archived
  Name                       Archived    Summary
  20261201T094822Z-old-task  2026-12-01  Old invoice import cleanup

1 archived bay in ~/workbays/.archive
```

An entry whose manifest records no archive date shows `-` in that column and is
reported on stderr; the date is not taken from the directory name. A live bay
whose manifest records an archive date is listed as live and reported on
stderr, because location wins over the manifest: the bay was left by a close
that failed after writing the date, and closing it again repairs it. `bay list`
repairs neither and changes nothing.

When nothing is there, the output is one line: `No bays in ~/workbays` or
`No archived bays in ~/workbays/.archive`.

### JSON

`--json` prints the same bays for tools:

```json
{
  "bays": [
    {
      "path": "/home/woba/workbays/fix-retry",
      "version": 1,
      "slug": "fix-retry",
      "created_at": "2026-12-01T09:48:21Z"
    }
  ]
}
```

`path`, `version`, `slug` and `created_at` have the meaning they have in the
other commands' output. `summary` and `description` are present when the
manifest has them and omitted when unset. `archived_at` is present whenever the
manifest records one, which for a live bay means it was left by a close that
failed after writing the date. An archived bay's `path` is the entry below `.archive`, and its `slug`
is the name it had before it was moved, without the archive date. The last
component of `path` is the entry's name and therefore the argument `bay restore`
takes. The `@` marker is human output only; a tool that needs it can compare
`path` with its own working directory. An empty listing is `{"bays": []}`.
Fields may be added, so consumers must ignore keys they do not recognise.

Warnings go to stderr and never change stdout, so `--json` stays parseable. That
includes an entry that is not a bay, the two reconciliation cases above, a
manifest whose version this binary does not write, and a stored summary or
description that violates its validation rules; manifest warnings are also
reported by the other commands.

## `bay cd <slug>`

`bay cd` moves the shell that ran it into a live bay. It takes the bay's name
and nothing else, and it says nothing on success: the shell being in the bay is
the report.

1. Validate the slug, as every command that takes one does.
2. Confirm a shell is listening for this run, by checking that
   `BAY_DIRECTIVE_FILE` names a regular file. The wrapper creates that file with
   `mktemp` before it runs the command, so an unset or empty variable, or one
   naming no usable file, means no shell would move.
3. Resolve the bay the name targets, by the rules above.
4. Write the bay's absolute path into the directive file.

The integration creates the file for every ordinary run and changes into the
directory written there once the command has finished, which is the only way a
child process can move the shell that ran it. See
[Shell integration](shell-integration.md).

No shell integration, which includes a script, an agent, `command bay`, a
variable set by something other than this run's wrapper, and a wrapper that
could not create a temporary file, is an error:

```console
$ bay cd fix-retry
bay: no shell to move: BAY_DIRECTIVE_FILE is unset or names no usable file; install the shell integration with the line printed by bay shell init zsh, which needs a temporary file it can create
```

The order matters: a shell that cannot be moved has no use for a configuration
problem or a bay that does not exist, so the missing integration is reported
before either is looked at. The name is still validated first, because a value
that could not name a bay is a mistake in the command line rather than in the
environment.

`bay cd` writes no `--json` record. A record is for a tool, and a tool does not
run inside the integration, where the command cannot work at all. stdout stays
empty, which also keeps the rule that a command never prints a directory for a
shell to read.

`bay cd` is also one way out of the archive: a `bay close` from inside a bay
leaves the shell below the archive, and the command moves it into a live bay
instead of a hand-written `cd`.

## `bay status [--bay <slug>]`

`bay status` reports the bay a command targets, the manifest read from it, and
what each of its projects holds that exists nowhere else. It changes no
reference, no tracked file, and no manifest.

```console
$ bay status --bay fix-retry
✓ Bay fix-retry at ~/workbays/fix-retry, created 2026-11-16T05:12:34Z
  repo: clean
  other: dirty
    ?? notes.md
    M src/lib.rs
    stash stash@{0}: WIP on fix-retry: 7c1d2b0 a note
    branch fix-retry: 2 commits on no remote
```

Changes are listed in path order, which is bay's own ordering rather than the
order git reports them in, and a project names at most ten of them and says how
many more there are. `--json` lists all of them.

A project is an immediate child of the bay that holds a git directory of its
own. The list therefore comes from the disk rather than from the manifest, and
a directory without a git directory, or a file in the bay root, is not reported
yet. A child whose git directory is not a real directory inside it, which is a
linked worktree or a submodule, is reported as uninspectable.

Each project is `clean` or `dirty`. A project is dirty when it holds any of:

| Finding | Meaning |
|---|---|
| No remote to push to | The project has no remote at all, so nothing in it can be stored anywhere else. Reported once for the project rather than per branch. |
| An uncommitted change | A tracked file differs from `HEAD` or from the index, or an untracked file is not ignored. Ignored files are left out. |
| A stash | An entry in the reflog of `refs/stash`. Nothing fetches or pushes that reference, so the work it holds exists only in this checkout. |
| A branch with commits on no remote | A local branch whose commits no remote reference holds, and whose content the remote's default branch does not already hold |
| A detached `HEAD` | `HEAD` is on no branch and at a commit no remote holds |
| An uninspectable project | Git could not be asked. Reported rather than assumed clean. |

A submodule that is initialised on a different commit than the project
records, or one with changes inside it, including untracked files, is an
uncommitted change. The project's own `diff.ignoreSubmodules` setting cannot
hide it, because the check asks git for submodule changes whatever that setting
says.

The status of the bay is the status of its projects: dirty when any project is.

Every stash is reported, whatever it holds. The entries are the ones
`git stash list` reports, newest first, which is git's own order. Whether a
stash's content also landed somewhere else is not asked: a stash is a
deliberate local save, and the containment test a branch gets would report a
stash whose change was committed and pushed as stored.

The reflog is read for stashes and nothing else. A commit that only the reflog
still names, which a `reset --hard` leaves behind, is not reported, because
finding it would mean reading every repository's reflog. That is a known limit
of the check, and one more reason `bay close` archives rather than deletes.

A project whose only remote is `local`, which `bay add` points at the checkout
the project was copied from, is checked like any other: that checkout is a place
its work exists, so the checks can pass. When it is clean, `bay status` and
`bay close` warn on stderr that its work is stored only on this machine, because
nothing has been pushed anywhere. A project that also holds work of its own is
reported by that work rather than by a warning.

### When a branch counts as stored

A branch is stored when a remote holds its commits, which is the answer
`git rev-list <branch> --not --remotes` gives. The `local` remote is left out
when the project has a remote of its own, because `bay add` points it at the
checkout the project was copied from, so its references name another checkout on
this machine rather than anything a server holds. A project whose only remote is
`local` has nowhere else for its work to be, so there `local` is what is
checked, against the references `bay add` recorded from that checkout.

Branch names are resolved as full references throughout, because git prefers a
tag of the same name over a branch, which would judge the tag's commits and
report a branch as stored when it is not.

Everything is squash-merged and the source branch is deleted on merge, so a
finished task's branch has commits on no remote. Commits alone would therefore
report every completed bay as unsafe. A branch is also stored when merging it
into the remote's default branch would change nothing, which is the state a
squash merge leaves behind: `git merge-tree --write-tree` merges the two
without touching the index, the working tree, or any reference, and a result
equal to the target's own tree means the branch adds nothing to it. The same
answer covers a branch that was merged without squashing, and one whose change
landed independently.

Anything git cannot answer counts as not stored, including a conflict and a git
too old for `--write-tree`. An undetected merge costs a `--force`; an assumed
one costs the work. A detached `HEAD` is judged the same way: it is reported
when its commit is on no remote.

`bay` needs git 2.38 or newer for this. On an older git the check cannot answer
at all, so everything is reported rather than assumed safe.

Nothing fetches, except the one `git fetch local` that `bay add` runs for a
project with no remote of its own. A branch counts as stored against what the
bay last fetched, so a merge that landed upstream since then leaves the branch
reported until something fetches. Reading no network is deliberate: `bay status`
is called repeatedly by agents, and a fetch writes references.

### Output

`--json` prints the same report for tools:

```json
{
  "path": "/home/woba/workbays/fix-retry",
  "version": 1,
  "slug": "fix-retry",
  "created_at": "2026-11-16T05:12:34Z",
  "status": "dirty",
  "projects": [
    {
      "name": "repo",
      "path": "/home/woba/workbays/fix-retry/repo",
      "url": "git@github.com:owner/repo.git",
      "remotes": ["local", "origin"],
      "status": "dirty",
      "changes": [
        {"code": "??", "path": "notes.md"}
      ],
      "stashes": [
        {
          "reference": "stash@{0}",
          "commit": "9f1c0a7b3d5e8f2a4c6b8d0e1f3a5c7b9d1e3f5a",
          "message": "WIP on fix-retry: 7c1d2b0 a note"
        }
      ],
      "branches": [
        {"name": "fix-retry", "commits_on_no_remote": 2}
      ],
      "detached": null,
      "unreadable": null
    }
  ]
}
```

`path` has the meaning it has in `bay create`'s output, optional `summary` and
`description` are included when set, and `archived_at` is added when the
manifest records it. Human output does not print the descriptions; use
`bay summary` and `bay description` for that. The human line gains an archive
date:

```console
$ bay status --bay fix-retry
✓ Bay fix-retry at ~/workbays/fix-retry, created 2026-11-16T05:12:34Z, archived 2026-11-20T01:02:03Z
```

`url` is the URL the project's `origin` remote points at, and is null when it
has none or git cannot report it, so a project that failed after its remote was
read reports both a `url` and an `unreadable` reason. `remotes` is every remote
the project has, in name order, which is where its work can be stored; it is
empty when git could not be asked at all, and `unreadable` says so. `changes`,
`stashes` and `branches` are empty, and `detached` and `unreadable` are null,
when nothing of that kind was found. A project is `clean` when it has at least
one remote and the other findings are empty. `code` is the code git's porcelain
status gives the change, such as `M`, `A`, or `??`. `stashes` is every stash
entry, newest first, each with the reference git prints for it, the stash
commit, and git's description of it. `reference` is the entry's position in the
reflog, so it renumbers as entries are added and dropped; `commit` is what
identifies the entry. `detached` is an object carrying the commit `HEAD` is at.
`unreadable` is the reason the project could not be inspected. Fields may be
added, so consumers must ignore keys they do not recognise.

The scope of `clean` is what the check reads: the project's tracked and
untracked files, its stash entries, its local branches, and whether `HEAD` is
detached. Files in the bay root, files in a directory that holds no checkout,
ignored files, and commits kept alive only by a reflog sit outside it and are
not part of the answer. Widening or narrowing that scope changes what `clean`
means, so it is a change to this contract rather than a detail of the check.

`bay status` has no `warnings` of its own: the only warning it prints is for a
clean project whose `remotes` name nothing but `local`, which a tool can read
from the project itself. `bay close` reports it because an archived bay has no project
list to read.

`bay status` changes no reference, no tracked file, and no manifest. It does
let git refresh a project's index stat cache, which is a cache, and testing a
branch for containment writes unreferenced objects that git collects later.

A manifest whose shape this binary can read is read whatever `version` it
records, so a field added by a later version does not make an older bay
unusable. When the version is not the one this binary writes, the bay is still
reported and the difference is noted on stderr. A manifest this binary cannot
read is reported against its version when that version is ahead of this binary,
because that needs a newer `bay` rather than a repaired manifest. Tolerance of
an unrecognised version is part of the
[manifest decision](../decisions/2026-11-16-locate-bays-by-a-manifest-in-each-bay.md).

## `bay close [--bay <slug>]`

`bay close` archives the bay a command targets:

1. Confirm the target is a live bay and read its manifest.
2. Ask the status check whether closing would discard work. Without `--force`,
   refuse and change nothing when it would.
3. Create the archive directory if it is missing, and refuse if this bay's
   archive name is already taken.
4. Lock `.workbay.lock`, re-read the manifest, write it with `archived_at` set,
   and keep the lock held through the rename.
5. Rename the bay into the archive.
6. Ask the shell to leave, when the working directory was inside the bay.

```console
$ bay close --bay fix-retry
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
```

When the check finds work that exists nowhere else, close refuses, names what it
found, and changes nothing:

```console
$ bay close --bay fix-retry
bay: refusing to close bay /home/woba/workbays/fix-retry: repo has 2 uncommitted changes, 1 branch with commits on no remote; use --force to archive it anyway
```

`--force` archives it anyway and says what it discarded, after the bay is safely
in the archive:

```console
$ bay close --bay fix-retry --force
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
warning: forced close archived work that is not stored anywhere else: repo has 2 uncommitted changes, 1 branch with commits on no remote
```

`--json` prints the archived bay for tools:

```json
{
  "path": "/home/woba/workbays/.archive/20261117T221412Z-fix-retry",
  "version": 1,
  "slug": "fix-retry",
  "created_at": "2026-11-17T22:14:07Z",
  "archived_at": "2026-11-17T22:14:12Z",
  "discarded": null,
  "warnings": []
}
```

`path` is the bay's directory in the archive, not the directory it was in.
`archived_at` is the same moment the directory name records. `discarded` is
what a forced close archived without it being stored anywhere else, and is null
when there was nothing, so a tool that force-closes can record what it did.
`warnings` is what close said on stderr, as a clause per project, which today is
only a clean project whose work is stored in a local checkout and nowhere else. A
manifest whose version is not the one this binary writes is reported on stderr,
as `bay status` reports it, because close rewrites the manifest.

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
path and reports that. Two closes running at the same time pass the status
check concurrently, but the lock serialises the manifest write and rename. The
second fails while acquiring the lock because the bay has moved or disappeared,
with nothing lost. Re-reading the manifest under the lock also preserves a
summary or description update that landed after the status check.

### The archive

An archived bay lives at `<root>/.archive/<YYYYMMDDTHHMMSSZ>-<name>`, where the
name is the bay's live directory name. The archive is nested inside the
workbays root so that closing is a rename on one filesystem rather than a copy,
and so that one setting configures both. A scan of the root for live bays
excludes `.archive` by name.

The timestamp is UTC to the second, written so that lexical order is
chronological, which sorts the archive and names the directory `bay restore`
takes. The archive date is the only part of the name `bay` chooses: the rest is
the live directory name, whatever it is, so nothing inside a bay can decide
where that bay moves. `archived_at` in the manifest is the record of when the
bay was archived and the only value `bay prune` uses to age it; the directory
name is a convenience for sorting and collision avoidance. See
[Archive bays inside the workbays root](../decisions/2026-11-17-archive-bays-inside-the-workbays-root.md),
[Name bays by their directory](../decisions/2026-11-18-name-bays-by-their-directory.md)
and [Prune archived bays by the manifest archive date](../decisions/2026-12-20-prune-archived-bays-by-the-manifest-archive-date.md).

A symbolic link at `.archive` is followed, so the archive may be a directory
reached through a link, which is how the root itself may be set up. An archive
on another filesystem fails at the rename. A bay whose directory name leaves no
room for the archive date in an archive name fails earlier, when the
destination is checked, so its manifest is not touched. Either way the bay
stays live.

### Refusing, and `--force`

The decision comes from the status check, not from `bay close` re-testing the
bay, so the two cannot disagree. A refusal names what it found and changes
nothing, and `--force` archives anyway, reporting what it discarded once the bay
is in the archive. The refusal is bounded by what the check implements: a
branch merged upstream since the bay last fetched is still reported, which is
the case `--force` exists for. See `bay status` above and
[Treat a branch as stored](../decisions/2026-11-30-treat-a-branch-as-stored.md).

### A working directory inside the bay

A bay is archived by renaming its directory, so a shell or agent whose working
directory is inside it keeps that directory, now below the archive, and
everything it writes lands there. `bay close` asks the shell to leave by writing
the [directive](shell-integration.md) `bay cd` uses, naming the directory
`cd_after_close_target` holds, which defaults to the home directory.

The move happens only when the working directory was inside the bay. A shell
somewhere else has nothing to leave, so `--cd` from outside the bay asks for no
move and says nothing.

`--cd` asks for the move for one run, `--no-cd` declines it, and giving both
flags is a malformed command that is refused before the bay is touched. Without
either flag, `cd_after_close` decides, and it defaults to moving the shell.
Setting it to `false` leaves the shell where it is.

A shell that cannot be moved is not a failure: the bay is in the archive either
way. What close says about it depends on whether anyone asked for the move,
which is the distinction `bay config show` reports as `(set)` against
`(default)`:

| Situation | What close says |
|---|---|
| The move happens | Nothing; the shell changes directory once the command finishes |
| The default applied and the shell cannot be moved | Warns that the working directory now points into the archive, naming where to go |
| The configuration or `--cd` asked and the shell cannot be moved | The same warning, then the reason the shell did not move, naming the archive |

```console
$ bay close --cd
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it
warning: archived bay fix-retry at ~/workbays/.archive/20261117T221412Z-fix-retry, but the shell did not change directory: BAY_DIRECTIVE_FILE is unset or names no usable file; install the shell integration with the line printed by bay shell init zsh, which needs a temporary file it can create
```

The first warning is the one close has always printed, and its last clause now
names the configured target rather than a fixed `~`, falling back to the home
directory when that target cannot be used. The second is the warning `bay create`
and `bay restore` print for a move they could not make, so a reader who sees only
stderr still learns where the bay went.

`--json` changes none of this. The directive is a separate channel, so a tool
that runs `bay close --json` under the shell integration still has its shell
moved; the record on stdout is simply unaffected by where the shell went, as it
is for `bay create --json`.

The target is checked before it is written into the directive. A directory that
is missing, or a path that is not a directory, is reported instead, because a
directive the shell cannot enter would be answered by the shell's own error
above the command's output. Without a usable `HOME`, a target written as `~`
cannot be resolved either; close reports that and leaves the shell alone.

`bay cd <slug>` still moves a shell that was left behind, whether by `--no-cd`
or by a close run that has no shell integration to use.

## `bay restore <name>`

`bay restore` puts an archived bay back in the workbays root. The argument is
the archived bay's directory name as it appears in the archive, including the
archive date:

```console
$ bay restore 20261117T221412Z-fix-retry
✓ Restored bay fix-retry to ~/workbays/fix-retry
```

1. Validate the name as a single directory name, and the name the archive date
   leaves behind as one too.
2. Confirm that the workbays root is a directory, and report it against the root
   when it is missing or is not one.
3. Confirm the entry in the archive is a bay.
4. Refuse if the bay's name is already taken in the root, naming the path. The
   pre-lock check refuses without creating anything; it is repeated under the
   lock for a destination that appears while waiting.
5. Lock `.workbay.lock` and read the manifest.
6. Clear `archived_at` in the manifest and write it while holding the lock.
7. Rename the bay out of the archive while still holding the lock.
8. Ask the shell to follow the bay, when its working directory was in the entry.

The bay's name is the argument with a leading archive date removed. A date is
recognised by its shape, eight digits, `T`, six digits and `Z`, followed by a
hyphen, so an entry moved into the archive by hand without one is restored
under its whole name. The name is not held to the slug grammar, because a bay
renamed by hand is archived under whatever name its directory has and has to
come back under that name.

The bay returns to `<root>/<name>`. A path already holding anything, a
directory or a file, is an error that changes nothing: restoring over another
bay would lose whichever of the two is older. The archive entry must be a bay,
so a symbolic link in the archive is refused as it is anywhere else.

Nothing checks the bay for work that is not safely stored, because restoring
discards none of it. Only closing needs that check.

The manifest is made live before the move, so a restored bay records no archive
date. A failure after that leaves the bay in the archive without the date,
which a repeated restore repairs. The other order would leave a live bay whose
manifest still reads as archived, with nothing to repair it.

`--json` prints the restored bay for tools:

```json
{
  "path": "/home/woba/workbays/fix-retry",
  "version": 1,
  "slug": "fix-retry",
  "created_at": "2026-11-16T05:12:34Z"
}
```

`path` is the bay's live directory. `archived_at` is absent because the bay is
live. `summary` and `description` are included when set and omitted otherwise.
Fields may be added, so consumers must ignore keys they do not recognise.

### Moving the shell

There are two reasons for a restore to move the shell, and they are decided
separately.

A shell standing in the archive entry has to move, because the restore renames
the directory it holds and nothing is left at the old path. It follows the bay
to `<root>/<name>`, which is where the shell was, one rename later. Nothing has
to ask for this: the bay's live directory is exactly where the shell belongs, so
the move is a repair rather than a preference.

A shell somewhere else is moved into the restored bay only when the
`cd_after_restore` setting is true or `--cd` is given. That is a preference, and
the default is to stay put, as it is for `bay create`.

`--no-cd` declines either move, and giving both flags is a malformed command
that is refused before the bay is restored.

The move is the directive `bay cd` uses, written after the bay is in place. A
run without the shell integration restores the bay, prints its success line,
and says what the shell is now holding:

```console
$ bay restore 20261117T221412Z-fix-retry --cd
✓ Restored bay fix-retry to ~/workbays/fix-retry
warning: restored bay fix-retry to ~/workbays/fix-retry, but the shell did not change directory: BAY_DIRECTIVE_FILE is unset or names no usable file; install the shell integration with the line printed by bay shell init zsh, which needs a temporary file it can create
```

A shell that was standing in the entry gets a second warning first, naming where
the bay went, because its working directory is the thing that no longer exists:

```console
$ bay restore 20261117T221412Z-fix-retry
✓ Restored bay fix-retry to ~/workbays/fix-retry
warning: the working directory was inside the archived bay, so it no longer exists; run cd ~/workbays/fix-retry to follow it
warning: restored bay fix-retry to ~/workbays/fix-retry, but the shell did not change directory: BAY_DIRECTIVE_FILE is unset or names no usable file; install the shell integration with the line printed by bay shell init zsh, which needs a temporary file it can create
```

With `--no-cd` the second warning is absent, because no move was attempted, and
the first one is all the reader gets. The warnings name the bay so that a reader
who sees only stderr still knows the bay is back in the root. `--json` output is
unchanged by any of this, and the move happens whatever the record says, as it
does for `bay close`.

`bay close` adds the reason only when the configuration asked for the move,
because the default there is a preference over where to go next. A restore that
follows the bay was not asked for, so its warning carries the reason as well:
nothing else says why the shell did not follow.

## `bay prune [--days <N>] [--dry-run]`

`bay prune` permanently removes archived bays that have been in the archive
longer than the retention period. It scans `<root>/.archive`, and a missing
archive is an empty run that creates nothing.

```console
$ bay prune --dry-run
Would prune archived bay fix-retry at ~/workbays/.archive/20261117T221412Z-fix-retry
Would prune 1 archived bay older than 30 days from ~/workbays/.archive

$ bay prune
✓ Pruned archived bay fix-retry at ~/workbays/.archive/20261117T221412Z-fix-retry
Pruned 1 archived bay older than 30 days from ~/workbays/.archive
```

The retention is `archive_retention_days` from the configuration, 30 days by
default, and `--days <N>` overrides it for one run. The number must be a
positive whole number of days. The command calculates one UTC cutoff from the
instant the run starts, `now - N days`, once per run. Every entry is judged
against that same cutoff.

Only an entry that is an archived bay with a valid manifest is a candidate. Its
age is the manifest's `archived_at`, and it is a candidate when that instant is
strictly before the cutoff; an entry archived exactly at the cutoff is kept.
The archive directory timestamp is never used to age an entry. Entries that are
not real bays, such as a symbolic link, a stray file, or a directory without a
manifest, are left in place and reported on stderr. A manifest that cannot be
read, that records no `archived_at`, or whose `archived_at` is not a valid
timestamp is reported and left in place, so a bay whose archive date is missing
or corrupt is never deleted. A manifest version this binary does not write is
reported before deletion.

`--dry-run` computes and reports the same candidates a real run would remove,
without changing anything. A real run removes the candidates in archive
directory-name order. The first removal error aborts the run: the error names
the entry that failed and the entries that were removed before it, and earlier
removals are not undone. A failed recursive removal can leave the failed entry
partially deleted, which cannot be undone either. Removal is a
recursive delete, so a pruned bay cannot be brought back with `bay restore`.

When the working directory is inside a candidate, the command warns on stderr
before removing anything:

```console
$ bay prune
warning: the working directory is inside archived bay fix-retry at /home/woba/workbays/.archive/20261117T221412Z-fix-retry; pruning removes the directory the shell holds
✓ Pruned archived bay fix-retry at ~/workbays/.archive/20261117T221412Z-fix-retry
Pruned 1 archived bay older than 30 days from ~/workbays/.archive
```

The command proceeds after warning, so the shell is left holding a directory
that no longer exists. When there are no candidates, the output is:

```console
$ bay prune
No archived bays older than 30 days in ~/workbays/.archive
```

`--json` prints the result for tools:

```json
{
  "dry_run": false,
  "days": 30,
  "cutoff": "2026-11-20T12:00:00.123456789Z",
  "archive": "/home/woba/workbays/.archive",
  "bays": [
    {
      "path": "/home/woba/workbays/.archive/20261117T221412Z-fix-retry",
      "version": 1,
      "slug": "fix-retry",
      "created_at": "2026-11-16T05:12:34Z",
      "archived_at": "2026-11-17T22:14:12Z"
    }
  ],
  "warnings": []
}
```

`bays` holds the entries the run removed, or would remove for a dry run, with
the same bay fields as `bay list --archived`: `path` is the archive entry and
`slug` is the name before the archive date. `warnings` is what the run reported
on stderr. `cutoff` is the calculated UTC instant, and `archive` is the archive
directory. Fields may be added, so consumers must ignore keys they do not
recognise.

`bay prune` is explicit: no other command runs it. Ageing by the manifest
narrows the archive decision, which left directory-name ageing to retention; see
[Prune archived bays by the manifest archive date](../decisions/2026-12-20-prune-archived-bays-by-the-manifest-archive-date.md).

## Deferred

These are deliberately absent until something needs them:

- **Searching projects.** `bay projects` takes no query argument yet, so a person
  filters the listing themselves. Matching names or paths waits until the
  listing is used enough to show what the filter needs to cover.
- **Choosing a library or a shadowed project.** `bay add <name>` always copies
  from the first library that holds the name. `bay libraries update --library
  <path>` selects libraries for updates by configured path, but library entries
  have no names, and a shadowed checkout cannot be targeted for `bay add`.
- **Project setup, and configured follow-up actions.** `bay add` copies from a
  project library, or clones from the URL it is given, and runs no setup.
  `bay libraries update` refreshes library checkouts in parallel and runs no
  configured follow-up commands for projects that received an update, such as
  a build or setup; that flow is deferred. Libraries can still be maintained by
  other tooling, `bay add` reads a library whether it is a working area kept by
  hand or a pristine one, and running a project's setup is not implemented.
  Nothing about the project list is stored in the manifest.
- **Status scanning beyond projects.** `bay status` inspects the projects in a
  bay and nothing else, so it says nothing about files in the bay root or in a
  directory that holds no git checkout. Those are scratch space by assumption
  for now.
- **A project with no remote at all.** `bay add` always gives a copied project
  a `local` remote, and warns when the source had no remote of its own, so this
  is a checkout made in a bay by hand rather than one bay added. Nothing in it can be
  stored anywhere else, so it is reported and `bay close` refuses until
  `--force`.
- **Automatic pruning.** `bay prune` is explicit; no other command runs it, and
  whether or how pruning becomes automatic is undecided.
- **Archived bays as targets.** Recognising an archived bay as the bay a
  command targets, including from a path that is not the configured root. A
  command that reports one will decode the bay's name from the archive
  directory name.
- **Per-bay files beyond the manifest, instructions, and lock sidecar.**
  `bay create` writes `AGENTS.md` and `.workbay.lock`. Sandbox configuration
  and other per-bay files wait for the features that read them.
- **A single overview command.** `bay show` could present a bay's identity and
  both descriptions in one place, but `bay list`, `bay summary`, and
  `bay description` cover the current uses, so it is deferred.
