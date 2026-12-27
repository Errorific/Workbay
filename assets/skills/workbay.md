# The bay command

A bay is one task's workspace: a directory holding a `workbay.json` manifest, an
`AGENTS.md`, and a checkout of every project the task needs. A bay is not a git
repository. Each project in it is a full checkout with its own refs, stash, and
config, so bays share no git state and several can have the same branch checked
out at once.

Bays live in the workbays root, `~/workbays` unless configured otherwise.
Closing a bay moves its directory into `<root>/.archive`.

## How this skill fits

This is the reference for the `bay` commands used to operate a bay: creating
one, recording what it is for, adding projects, checking status, closing or
restoring it, updating project libraries, and pruning the archive.

`working-in-a-bay` is a separate skill about conduct inside a bay: which
projects the task needs, how to add them, and what not to do to the bay you are
working in. It stacks on this one and assumes it, and it does not repeat the
command reference. Load it with `bay skills get working-in-a-bay` when you are
doing a task in a bay.

That conduct skill still needs this one. An agent working in a bay runs `bay add`
and `bay status` there, and the reference is what answers those. What the conduct
skill adds is which of the commands are yours to run against the bay you are in.

Setup and maintenance commands are in the `workbay-admin` guide: `bay config`,
`bay shell init`, `bay cd`, and the parts of `bay skills` that inspect, install,
update, or remove installed skills. Load it with `bay skills get workbay-admin`
when you need to configure the tool, manage installed skills, or set up shell
integration.

`bay --help` and `bay <command> --help` print the flags. `--json` is on every
command except `bay cd` and `bay shell init`, and is the integration contract, so
ignore keys you do not recognise: fields may be added and existing ones are not
renamed or removed.

## Finding the bay a command targets

- `bay add`, `bay status`, and `bay close` take the bay as an optional
  `--bay <slug>` option. With one they target `<root>/<slug>`; without one they
  target the bay holding the working directory, which is the first path
  component below the root, so running from inside a project inside a bay
  targets that bay. They do not accept a positional bay slug. `bay cd <slug>`
  takes a required positional slug.
- A slug is validated exactly as `bay create` validates one, so `../elsewhere`
  cannot name a directory outside the root.
- The root itself is not a bay, nothing outside the root is a bay, and an
  archived bay is not a target: a command that targets a bay reports an error
  when it runs inside one.
- A directory is a bay only when it holds a real `workbay.json`. A symlink is
  not a bay, and `bay` never adopts or writes into a directory without a
  manifest.

## Commands

| Command | Purpose |
|---|---|
| `bay create [slug] [--summary <text>] [--description <text>] [--cd\|--no-cd]` | Create a bay, its instructions, and its manifest |
| `bay summary [set\|clear] [--bay <slug>]` | Read or update a bay's summary |
| `bay description [set\|clear] [--bay <slug>]` | Read or update a bay's longer description |
| `bay add <url\|name> [--bay <slug>]` | Add a project to a bay |
| `bay projects` | List the projects in the configured project libraries |
| `bay libraries update [--library <path>] [--threads <N>] [--continue-on-failure]` | Refresh projects in the configured project libraries |
| `bay list [--archived]` | List live or archived bays |
| `bay cd <slug>` | Move the shell into a bay (see `workbay-admin`) |
| `bay status [--bay <slug>]` | Report what a bay holds that exists nowhere else |
| `bay close [--bay <slug>] [--force] [--cd\|--no-cd]` | Archive a bay |
| `bay restore <name> [--cd\|--no-cd]` | Put an archived bay back |
| `bay prune [--days <N>] [--dry-run]` | Permanently remove expired archived bays |
| `bay config init\|update\|show` | Write, update, or report the user configuration (see `workbay-admin`) |
| `bay skills list\|status\|get\|install\|update\|remove` | Manage the bundled agent skills (see `bay skills get` below) |
| `bay shell init <shell>` | Print the shell integration for a person to install (see `workbay-admin`) |

### `bay skills get <name>`

`bay skills get <name>` prints the guide for one bundled skill with no
frontmatter and nothing else. The guides are `workbay` (this one),
`working-in-a-bay` (conduct inside a bay), and `workbay-admin` (setup and
maintenance: configuration, installed skills, shell integration, and `bay cd`).
`bay skills list` names them with their descriptions.

To read the setup and maintenance reference, run:

```console
bay skills get workbay-admin
```

The remaining `bay skills` subcommands, which inspect, install, update, or
remove installed stubs, are documented in that guide.

### `bay create [slug]`

Creates `<root>/<slug>`, writes `AGENTS.md`, then writes the manifest. The
manifest is written last, so a failure before it leaves a directory `bay` does
not treat as a bay; a failed create removes the directory again.

- A supplied slug is lowercase ASCII letters, digits, and hyphens, starts and
  ends with a letter or digit, and is at most 64 characters. It is rejected, not
  normalised.
- When the slug is omitted, `bay create` generates one from three distinct
  random lowercase English words of 3 to 7 letters each, joined by hyphens. A
  generated slug is at most 23 characters. A generated name that collides with
  an existing path is replaced with another name, up to 32 attempts; a supplied
  name that already has a directory or file at its path is an error. Nothing is
  overwritten.
- `--summary TEXT` and `--description TEXT` record the bay's purpose when it is
  known; `--description -` reads stdin. They follow the same validation as the
  `bay summary` and `bay description` set commands and are checked before the
  bay is created.
- `--json` prints the shared bay record: `path`, `version`, `slug`, `created_at`,
  and `summary` or `description` when set.
- It warns on stderr when an installed skill stub is not the bundled one. The
  warning does not fail the create, and the `check_installed_skills` setting
  turns it off, along with the store read behind it.
- `--cd` moves the shell into the new bay and `--no-cd` leaves the shell where
  it is. The configuration setting `cd_after_create` decides when neither flag
  is given, and defaults to leaving the shell alone.
- Without the shell integration there is no shell to move, so a create that
  asked for the move still succeeds and warns that the shell did not move,
  naming the bay. An agent passes `--no-cd`, because nothing of its own reads a
  directive, and a configured move would otherwise warn on every create.
- `--cd` and `--no-cd` together are refused as a malformed command.

### `bay summary` and `bay description`

Read, set, or clear the two descriptions stored in the manifest. Both default
to the bay holding the working directory and take `--bay <slug>`.

- A bare getter prints the stored text. If it is unset the command prints an
  error on stderr and exits nonzero with empty stdout.
- `set [TEXT]` stores the argument, or reads stdin when no argument is given.
  With a terminal on stdin and no argument it errors instead of waiting.
- `clear` removes the value and succeeds when it is already unset.
- Values are trimmed; empty values are rejected. The summary is single-line,
  rejects all control characters and Unicode line or paragraph separators, and
  is limited to 180 Unicode characters. The description keeps newlines and
  tabs, rejects other control characters, and has no length limit.
- `--json` prints the shared bay record, with `summary` and `description`
  present when set and omitted otherwise. An unset getter still fails.
- Mutations serialise through `.workbay.lock` in the bay. Never edit or delete
  it, and never edit the manifest directly.

### `bay add <url|name> [--bay <slug>]`

Adds one project to a bay. A target written as a URL is cloned; anything else is
the name of a project in a configured library.

- Only `https://`, `ssh://`, and the scp-like `[user@]host:path` form are
  accepted. Local paths, `file://`, `git://`, and `ext::` are rejected, because
  `ext::` runs a command and a local path is not a remote.
- The project's directory is named after the last path segment of the URL with a
  trailing `.git` removed.
- A name is copied from the first configured library that holds it. The copy
  starts on the project's default branch with nothing uncommitted, at the
  fetched `origin` default commit when `origin` has that branch and at the
  local branch otherwise. It keeps the source's `origin` and gains a `local`
  remote pointing at the source. The source's other branches, stashes, and
  ignored files are not copied.
- A clone gets `origin` set to the URL.
- An existing directory or file at the project's path is an error.
- No project setup runs. Initialise submodules and install dependencies as the
  project's own instructions say.
- A copied project whose source had no remote keeps no `origin` of its own,
  and the command warns that nothing is stored on a server.

### `bay projects`

Lists each library's projects and paths by name then library order. Missing
libraries are skipped; unreadable ones are errors. Entries pass the same
checkout check `bay add` uses. A later duplicate is kept, marked
`(shadowed by <path>)` with the path `bay add` copies. `--json` reports
`projects` entries with `name`, `path`, and `shadowed_by` when shadowed.

### `bay libraries update [--library <path>] [--threads <N>] [--continue-on-failure]`

Refreshes the projects it attempts in the configured libraries in parallel,
updating at most `library_update_threads` projects at once (5 by default) and
including shadowed checkouts. Discovery stays sequential, a library directory
configured more than once, including through a symlink alias, is read once at
its first configured path, and each distinct checkout is touched once. Missing
libraries are skipped; unreadable ones are errors. `--threads <N>` overrides
the thread count for one run and must be a positive integer.
Each project with an `origin` is fetched first. Its local default branch is
then fast-forwarded when safe: the ref moves alone when another branch or a
detached `HEAD` is checked out, unless another worktree holds that branch, and
the working tree moves too when the clean default branch is checked out. A
busy, dirty, ahead, or diverged default branch, one checked out in another
worktree, or a fast-forward that would overwrite ignored or untracked files keeps its branch
after the fetch, with the reason reported. Update never switches branches,
stashes, cleans, rebases, or updates submodules. It is the only command that
writes to a library.

`--library <path>` restricts the run to configured libraries and may be
repeated; a leading `~` expands and an unconfigured path is an error. After
`library_update_failure_threshold` failed projects (4 by default), update stops
starting new projects, lets in-flight projects finish, and exits nonzero
reporting the threshold reached and how many projects were not attempted;
`--continue-on-failure` attempts every project instead. The summary and JSON
`failed_count` keep the actual failed touched count, which in-flight work can
raise above the threshold. One line reports each touched project as it
finishes in completion order, followed by a summary counting touched projects;
`--json` collects touched `projects` in discovery order with `name`, `path`,
`branch` when known, `status` (`updated`, `up_to_date`, `fetched`, `skipped`,
or `failed`), and `reason` when applicable, plus `failed_count`,
`failed_projects` (`name`, `path`, and `reason` when present), `aborted`, and
`not_attempted`. Failures print the full report and then exit nonzero.

### `bay list [--archived]`

Reads directory entries and manifests and runs no git command.

- The `@` marks the bay the working directory is in. In a live listing the
  date is when the bay was created; in an archived listing it is when the bay
  was archived, or `-` when the manifest records none.
- The Summary column shows the summary, or the trimmed first line of the
  description when there is no summary, or `-`. The displayed value is
  truncated to 60 characters with `...`. Archived listings show summaries too.
- A directory that is not a bay is reported on stderr rather than listed. A
  missing root is an empty listing, not an error.
- `--archived` lists the archive instead. In the table each name is the argument
  `bay restore` takes, and carries the archive date unless the entry was moved
  into the archive by hand.
- `--json` reports a `bays` array of bay records. An archived record's `slug` is
  the name without the archive date, so take the restore argument from the last
  component of `path`.

### `bay status [--bay <slug>]`

Reports, per project, what exists nowhere else:

- uncommitted and untracked files, naming up to ten of them;
- every entry in the reflog of `refs/stash`;
- branches whose commits no remote holds;
- a detached `HEAD` at a commit no remote holds;
- a project with no remote to push to, or one git cannot read.

A branch also counts as stored when merging it into the remote's default branch
would change nothing, which is what a squash merge leaves behind. For a branch
and for a detached `HEAD`, the `local` remote does not count as one holding work
when the project has another remote, because it names the checkout the project
was copied from. The check reads only what the bay has fetched: no network, no
merge-request lookup.

It changes no reference, tracked file, or manifest, so it is safe to run at any
time. Files in the bay root and directories that hold no checkout of their own
are not reported. A project copied from a checkout with no remote of its own is
judged against that checkout, so it can report clean while nothing is on a
server; the warning says so.

A dirty report is still a success and exits 0; a non-zero status means the
command itself failed. Read the output, or use `--json`, to decide anything. The
JSON carries the bay's `path`, `version`, `slug`,
`created_at`, optional `summary` and `description`, a `status` of `clean` or
`dirty`, and a `projects` array whose entries carry `name`, `path`, `url`,
`remotes`, `status`, `changes`, `stashes`, `branches`, `detached`, and
`unreadable`. Human status output does not print the descriptions; use
`bay summary` or `bay description` for those.

### `bay close [--bay <slug>] [--force]`

Archives a bay by moving its directory to
`<root>/.archive/<UTC timestamp>-<name>`, where the name is the bay's directory
name, and records the archive date in the manifest. It archives, it never
deletes, so a mistake costs a restore.

- Without `--force` it refuses while `status` finds anything, naming what it
  found. Push the work, or deal with it, rather than forcing.
- `--force` archives anyway and names what it discarded. Use it only for a
  finding you have already judged genuinely disposable; it is not a way past an
  error message.
- `--json` reports the bay record with `discarded`, what a forced close archived
  without it being stored anywhere else, and `warnings`.
- An archived bay is not a target: a command that targets a bay reports an
  error when it runs inside one.
- Closing a bay the shell is inside renames the directory the shell holds, so
  `bay close` moves the shell to `cd_after_close_target`, the home directory by
  default. That happens when the setting is left at its default of `true`.
  `--no-cd` turns it off for one run, which is what an agent passes when the
  configuration turns on the reporting: the agent has no shell to move, so it
  should `cd` out itself before closing, and `--no-cd` keeps
  `cd_after_close = true` from adding a warning about a move that could never
  happen.
- Without the shell integration there is no shell to move, so a close still
  succeeds and warns that the working directory now points into the archive,
  naming where the shell belongs. A close asked to move the shell, with `--cd`
  or with `cd_after_close = true` written in the configuration, also says why
  it could not.
- `--cd` moves the shell only when it was inside the bay being closed. A close
  run from anywhere else moves nothing.
- `--cd` and `--no-cd` together are refused as a malformed command.

### `bay restore <name>`

Takes an archive entry's name, which is the archive date and the name the bay
had, or just the name for an entry moved into the archive by hand. It moves the
bay back to `<root>/<slug>` under the name it had before, and refuses when
something already holds that name.

- `--cd` moves the shell into the restored bay and `--no-cd` leaves the shell
  where it is. The configuration setting `cd_after_restore` decides when neither
  flag is given, and defaults to leaving the shell alone.
- A shell whose working directory is inside the archive entry follows the bay
  when the restore renames that entry, whatever `cd_after_restore` says: the
  directory it holds does not exist afterwards, and the bay's live path is where
  it belongs. `--no-cd` is the only thing that declines this, and the command
  then warns that the directory is gone and names the live path.
- Without the shell integration there is no shell to move, so a restore still
  succeeds and warns what the shell is holding: the reason it did not move, and,
  for a shell that was inside the entry, that the directory no longer exists.
  An agent passes `--no-cd`, because nothing of its own reads a directive, and
  it should `cd` out of the archive first if it is standing there.
- `--cd` and `--no-cd` together are refused as a malformed command.

### `bay prune [--days <N>] [--dry-run]`

Permanently removes archived bays that have been in the archive longer than the
retention period.

- The retention is the `archive_retention_days` setting, 30 days by default,
  and `--days` overrides it for one run. Days must be a positive whole number.
- The age of an archived bay is its manifest's `archived_at`, never the
  timestamp in the archive directory name. A single UTC cutoff is calculated
  once per run, and a bay is a candidate only when its archive date is strictly
  before that cutoff.
- Only real archived bays are candidates. Entries that are not bays, have an
  unreadable manifest, or record no valid `archived_at` are left in place and
  reported on stderr.
- `--dry-run` reports the same candidates without removing anything.
- Candidates are removed in archive directory-name order. The first removal
  error aborts the run, naming what was removed before the failure and the
  entry that failed. Removal is permanent, so `bay restore` cannot bring the bay
  back.
- If the working directory is inside a candidate, the command warns on stderr
  before deleting it and continues.
- `--json` reports `dry_run`, `days`, `cutoff`, `archive`, `bays` (each with the
  bay record fields and no archive date in `slug`), and `warnings`.

## Rules that keep work safe

- Never write files directly into a project library, a bay you are not working
  in, or anything under `.archive`. Change a library only with `bay libraries
  update`, and a bay through `bay`.
- Never edit `workbay.json`, `.workbay.lock`, or a bay's `AGENTS.md`. `bay`
  owns them, and the manifest is what makes a directory a bay. Use
  `bay summary` and `bay description` to change the descriptions.
- Never delete, move, or rename a bay directory by hand. A bay is its directory,
  and a hand-made name outside the slug grammar cannot be named on the command
  line.
- Do not close a bay you are working in. The work has to be pushed first, and
  the decision is not yours while you are the one doing the task.
- Do not run `bay prune` unless someone asks for it: it permanently deletes
  archived bays, and `bay restore` cannot bring them back.
- Before creating a bay, run `bay list` for one that already holds the task.
  Bays are cheap, but two bays for one task split the work and neither is
  complete.
- Do not work around a refusal. `bay close` refusing unsafe work and `bay add`
  refusing an existing path both protect something that already exists.
