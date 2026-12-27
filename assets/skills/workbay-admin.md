# Configuring and maintaining Workbay

This is the reference for the `bay` commands used to configure and maintain
Workbay: the user configuration, the bundled agent skills, and the shell
integration. It assumes `workbay`, the reference for the commands used to
operate a bay, and `working-in-a-bay`, the conduct playbook for a task inside a
bay. Load it with `bay skills get workbay-admin` from `workbay` when you need
one of these commands.

## Commands

| Command | Purpose |
|---|---|
| `bay config init\|update\|show` | Write, update, or report the user configuration |
| `bay skills list\|status\|get\|install\|update\|remove` | Manage the bundled agent skills |
| `bay shell init <shell>` | Print the shell integration for a person to install |
| `bay cd <slug>` | Move the shell into a bay |

### `bay config init|update|show`

The configuration is `$XDG_CONFIG_HOME/workbay/config.toml`, falling back to
`~/.config/workbay/config.toml` when `XDG_CONFIG_HOME` is unset or not absolute.

```toml
workbays_root = "~/workbays"
archive_retention_days = 30
library_update_threads = 5
library_update_failure_threshold = 4
cd_after_create = false
cd_after_restore = false
cd_after_close = false
cd_after_close_target = "~/src"
check_installed_skills = true

[[project_library]]
path = "~/src"
```

- `workbays_root` defaults to `~/workbays`.
- `archive_retention_days` defaults to `30`, and sets how many days `bay prune`
  keeps archived bays. `--days <N>` overrides it for one run. It must be a
  positive whole number; zero is rejected with an error naming the setting. No
  other command prunes automatically.
- `library_update_threads` defaults to `5`, and sets how many projects
  `bay libraries update` updates at once. `--threads <N>` overrides it for one
  run. It must be a positive whole number; zero is rejected with an error
  naming the setting.
- `library_update_failure_threshold` defaults to `4`, and sets how many failed
  projects `bay libraries update` allows before it stops starting new ones.
  `--continue-on-failure` disables the abort for one run and attempts every
  project. It must be a positive whole number; zero is rejected with an error
  naming the setting.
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
- Each `project_library` is a directory of project checkouts. `bay libraries
  update` is the only command that writes to one, and only its immediate
  children are searched.
- `init` writes a commented starter file and refuses when one already exists.
- `update` rewrites the configuration from the current template. Every setting
  the file names is written into its documented place as an active line,
  including one whose value matches its default, and `project_library` entries
  keep their order. Custom comments are replaced by the template's comments.
  Settings this version does not recognise are re-serialised after the
  documented scalar settings and before any `project_library` tables, so they
  stay top-level and updating with an older `bay` does not drop a newer
  setting. The existing file is parsed and validated first, and a missing
  file is an error pointing at `bay config init`.
- `update --print` prints the updated configuration instead of writing it.
  `--print --json` reports an object whose `config` field is that text as a
  string. `update --output-file <path>` writes to another file instead of the
  configuration file; its parent directory must exist, and the two options
  cannot be combined. Without `--print`, `--json` reports the written `path`.
  `update` writes atomically, keeps an existing file's permissions, and refuses
  to write through a symbolic link.
- `show` reports the effective configuration and the file it came from, marking
  every setting `(set)` when the file named it and `(default)` when it did not.
  That marker is what tells a configured `cd_after_close` from the default one,
  which differ in what the command reports about a shell it could not move.

### `bay skills list|status|get|install|update|remove`

`bay` bundles three skills: `workbay`, `working-in-a-bay`, and `workbay-admin`.
Each has a guide, which is what `bay skills get` prints. Only `workbay` and
`working-in-a-bay` have a stub, which is the whole of what an install writes
into a skill store. `workbay-admin` has no stub and is not installed; its guide
is reached from the other guides with `bay skills get workbay-admin`.

- `list` is the catalog: every skill `bay skills get` can print, with the
  description that tells an agent when to load it. It reads no skill store.
- `status [--dir DIR]` reports the state of each bundled stub in the store. It
  covers the skills with stubs; `workbay-admin` has none to report.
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
file. The `bay skills` commands never remove a directory recursively, so a
directory that holds anything is left for you to clear before running the command
again.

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
- Completion covers live bay names for `bay cd <slug>` and the `--bay` option
  on `bay status`, `bay close`, and `bay add`. It also covers archive entry
  names for `bay restore` and project names in the libraries for `bay add`.
  Nothing completes for `bay create`'s slug, which is new when supplied and
  generated when omitted.
- The function changes the shell's directory when a command writes a directory
  into the file `BAY_DIRECTIVE_FILE` names. `bay cd`, `bay create`,
  `bay restore`, and `bay close` when it archived the bay the shell was in do
  this.
- Only `zsh` is accepted; another shell is refused and the supported ones are
  listed.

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
