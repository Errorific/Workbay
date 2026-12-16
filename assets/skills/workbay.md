# The bay command

A bay is one task's workspace: a directory holding a `workbay.json` manifest, an
`AGENTS.md`, and a checkout of every project the task needs. A bay is not a git
repository. Each project in it is a full checkout with its own refs, stash, and
config, so bays share no git state and several can have the same branch checked
out at once.

Bays live in the workbays root, `~/workbays` unless configured otherwise.
Closing a bay moves its directory into `<root>/.archive`.

## How this skill fits

This is the reference for the `bay` command. It describes the tool, not a role,
so it applies to every invocation: setting up a bay, checking one, closing one,
or asking for the status of the bay you are standing in.

`working-in-a-bay` is a separate skill about conduct inside a bay: which
projects the task needs, how to add them, and what not to do to the bay you are
working in. It stacks on this one and assumes it, and it does not repeat the
command reference. Load it with `bay skills get working-in-a-bay` when you are
doing a task in a bay.

That conduct skill still needs this one. An agent working in a bay runs `bay add`
and `bay status` there, and the reference is what answers those. What the conduct
skill adds is which of the commands are yours to run against the bay you are in.

`bay --help` and `bay <command> --help` print the flags. `--json` is on every
command except `bay cd` and `bay shell init`, and is the integration contract, so
ignore keys you do not recognise: fields may be added and existing ones are not
renamed or removed.

## Finding the bay a command targets

- `bay add`, `bay status`, and `bay close` take an optional slug. With one they
  target `<root>/<slug>`; without one they target the bay holding the working
  directory, which is the first path component below the root, so running from
  inside a project inside a bay targets that bay. `bay cd` takes a required
  slug.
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
| `bay create [slug] [--cd\|--no-cd]` | Create a bay, its instructions, and its manifest |
| `bay add <url\|name> [slug]` | Add a project to a bay |
| `bay projects` | List the projects in the configured project libraries |
| `bay list [--archived]` | List live or archived bays |
| `bay cd <slug>` | Move the shell into a bay |
| `bay status [slug]` | Report what a bay holds that exists nowhere else |
| `bay close [slug] [--force] [--cd\|--no-cd]` | Archive a bay |
| `bay restore <name> [--cd\|--no-cd]` | Put an archived bay back |
| `bay config init\|show` | Write or report the user configuration |
| `bay skills list\|status\|get\|install\|update\|remove` | Manage the bundled agent skills |
| `bay shell init <shell>` | Print the shell integration for a person to install |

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
- `--json` prints the bay's `path`, `version`, `slug`, and `created_at`.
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

### `bay add <url|name> [slug]`

Adds one project to a bay. A target written as a URL is cloned; anything else is
the name of a project in a configured library.

- Only `https://`, `ssh://`, and the scp-like `[user@]host:path` form are
  accepted. Local paths, `file://`, `git://`, and `ext::` are rejected, because
  `ext::` runs a command and a local path is not a remote.
- The project's directory is named after the last path segment of the URL with a
  trailing `.git` removed.
- A name is copied from the first configured library that holds it. The copy
  starts on the project's default branch with nothing uncommitted, keeps the
  source's `origin`, and gains a `local` remote pointing at the source. The
  source's other branches, stashes, and ignored files are not copied.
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

### `bay list [--archived]`

Reads directory entries and manifests and runs no git command.

- The `@` marks the bay the working directory is in. In a live listing the
  date is when the bay was created; in an archived listing it is when the bay
  was archived, or `-` when the manifest records none.
- A directory that is not a bay is reported on stderr rather than listed. A
  missing root is an empty listing, not an error.
- `--archived` lists the archive instead. In the table each name is the argument
  `bay restore` takes, and carries the archive date unless the entry was moved
  into the archive by hand.
- `--json` reports a `bays` array of bay records. An archived record's `slug` is
  the name without the archive date, so take the restore argument from the last
  component of `path`.

### `bay status [slug]`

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
`created_at`, a `status` of `clean` or `dirty`, and a `projects` array whose
entries carry `name`, `path`, `url`, `remotes`, `status`, `changes`, `stashes`,
`branches`, `detached`, and `unreadable`.

### `bay close [slug] [--force]`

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

### `bay cd <slug>`

Moves the shell into a live bay. This is for a person at an interactive shell
with the shell integration installed, not for an agent: the command changes
directory by writing to the file the integration changes into afterwards, which
no child process can do by itself. Without the integration it fails and names
the line to install.

- The slug is required, and is validated like every other bay name.
- It prints nothing on success, and it has no `--json` record.
- It is one way out of the archive if `bay close --no-cd` left the shell there.
- An agent cannot use it: run `cd` in its place.

### `bay config init|show`

The configuration is `$XDG_CONFIG_HOME/workbay/config.toml`, falling back to
`~/.config/workbay/config.toml` when `XDG_CONFIG_HOME` is unset or not absolute.

```toml
workbays_root = "~/workbays"
cd_after_create = false
cd_after_restore = false
cd_after_close = false
cd_after_close_target = "~/src"
check_installed_skills = true

[[project_library]]
path = "~/src"
```

- `workbays_root` defaults to `~/workbays`.
- `cd_after_create` defaults to `false`, and makes `bay create` move the shell
  into the new bay. `--cd` asks for the move for one run and `--no-cd` declines
  it, whatever the setting says.
- `cd_after_restore` defaults to `false`, and does the same for `bay restore`
  with the bay it restored.
- `cd_after_close` defaults to `true`, and moves the shell out of a bay
  `bay close` archived from under it. Writing it in the file, even as `true`,
  also makes the command report a shell it could not move; the default stays
  quiet about that, because an unconfigured close has always warned only that
  the working directory points into the archive. `--cd` and `--no-cd` override
  it for one run.
- `cd_after_close_target` defaults to `~`, and names the directory
  `cd_after_close` moves the shell into. It must exist when the move happens.
- `check_installed_skills` defaults to `true`, and makes `bay create` check the
  stubs in the default store and warn about each one that is not the bundled
  stub. It governs only that automatic check: the `bay skills` commands are
  asked for directly, so they read and write the store whatever it says.
- Each `project_library` is a directory of project checkouts. A library is a
  read-only source: `bay` never writes to one, and only its immediate children
  are searched.
- `init` writes a commented starter file and refuses when one already exists.
- `show` reports the effective configuration and the file it came from, marking
  every setting `(set)` when the file named it and `(default)` when it did not.
  That marker is what tells a configured `cd_after_close` from the default one,
  which differ in what the command reports about a shell it could not move.

### `bay skills list|status|get|install|update|remove`

`bay` bundles two skills, `workbay` and `working-in-a-bay`. Each one has a guide,
which is the text you are reading, and a stub, which is the whole of what an
install writes into a skill store.

- `list` is the catalog: every skill `bay skills get` can print, with the
  description that tells an agent when to load it. It reads no skill store.
- `status [--dir DIR]` reports the state of each bundled stub in the store.
- `get <name>` prints the guide, with no frontmatter and nothing else.
- `install [--dir DIR] [--force]` writes every bundled stub into the store,
  defaulting to `~/.agents`, at `<store>/skills/<name>/SKILL.md`. It writes only
  what is missing. Without `--force` it refuses anything else, and says which
  command the state calls for: `bay skills update` for an older stub, and
  `--force` for a newer stub or a file it cannot account for.
- `update [--dir DIR] [--force]` refreshes installed stubs. It writes an older
  stub and leaves a current one alone. It refuses a newer stub, and refuses a
  file it cannot account for, unless `--force` is given.
- `remove [--dir DIR] [--force]` deletes installed stubs. A skill that is not
  installed is a success that says so, so a cleanup script can run it without
  checking first. It refuses a newer stub, and refuses a file it cannot account
  for, unless `--force` is given.
- `--dir` is the store root, not the `skills` directory inside it, and must be
  absolute or start with `~`. A relative path is rejected, because a subcommand
  runs with its working directory in a bay that may later be archived.

The stub tells an agent to run `bay skills get <name>` and follow the guide it
prints. The guide lives in the running `bay`, so an installed copy cannot carry
guidance that a later release has replaced. The stub records a revision, a plain
integer bumped by one whenever the stub text changes. It exists only so that a
stub written by a newer `bay` is not silently replaced by an older one; the
installed stub is compared byte for byte against the bundled one, and the
revision orders them only for that guard.

`bay create` warns about each installed stub that is not the bundled one, and
`check_installed_skills = false` turns that check off. It does not change what
`bay skills status` reports: that command was asked about the store, so it
answers whatever the setting says.

A file that `bay` cannot account for means the store was changed in a way bay
did not anticipate: no readable frontmatter, a file bay cannot read, another
skill's name, no integer revision, the bundled revision with different text, a
link whose target is missing, or a file or link occupying the skill's own
directory. `bay skills install --force` replaces such a file and `bay skills
remove --force` deletes it; `bay skills update` refuses it. That covers an empty
directory where the file belongs and a link that does not resolve to a regular
file. The one thing neither command does is delete a directory that holds
anything: `bay` never removes a directory recursively, so clear it yourself and
run the command again.

`install` writes through a symlinked `SKILL.md` that resolves to a regular file,
so a store managed by a dotfile tool keeps its link. A link that resolves to
nothing, or to something that is not a regular file, is unlinked and replaced
with a regular file.

`remove` unlinks a symlinked `SKILL.md` or a symlinked skill directory rather
than deleting the files the link names, so a store managed by a dotfile tool
keeps its files. It reports the path it removed, which is the skill directory
when that is what was linked. `remove` also deletes the skill's own directory
when it is left empty, never recursively, and leaves `<store>/skills` in place.

### `bay shell init <shell>`

Prints the shell integration for the shell named, which is `zsh`. It is for a
person setting up their own completion, not for an agent: it defines a shell
function, so it changes nothing about how a script or an agent runs `bay`.

- The output is the code a startup file evaluates, and its header names the line
to add: `if command -v bay >/dev/null 2>&1; then eval "$(command bay shell init zsh)"; fi`
- Completion covers live bay names (`bay cd`, `bay status`, `bay close`,
  `bay add`), archive entry names (`bay restore`), and project names in the
  libraries (`bay add`). Nothing completes for `bay create`'s slug, which is new
  when supplied and generated when omitted.
- The function changes the shell's directory when a command writes a directory
  into the file `BAY_DIRECTIVE_FILE` names. `bay cd`, `bay create`,
  `bay restore`, and `bay close` when it archived the bay the shell was in do
  this.
- Only `zsh` is accepted; another shell is refused and the supported ones are
  listed.

## Rules that keep work safe

- Never write files directly into a project library, a bay you are not working
  in, or anything under `.archive`. Change a bay through `bay`.
- Never edit `workbay.json` or a bay's `AGENTS.md`. `bay` owns both, and the
  manifest is what makes a directory a bay.
- Never delete, move, or rename a bay directory by hand. A bay is its directory,
  and a hand-made name outside the slug grammar cannot be named on the command
  line.
- Do not close a bay you are working in. The work has to be pushed first, and
  the decision is not yours while you are the one doing the task.
- Before creating a bay, run `bay list` for one that already holds the task.
  Bays are cheap, but two bays for one task split the work and neither is
  complete.
- Do not work around a refusal. `bay close` refusing unsafe work and `bay add`
  refusing an existing path both protect something that already exists.
