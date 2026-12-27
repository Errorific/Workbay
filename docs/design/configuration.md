# Configuration

User configuration is a single TOML file. It holds settings that belong to a
person rather than to a bay. Per-bay state lives in each bay's manifest, not
here. For why the file lives where it does and is written in TOML, see
[Store user configuration in an XDG TOML file](../decisions/2026-11-13-store-user-configuration-in-xdg-toml.md).

## Location

| Condition | Path |
|---|---|
| `XDG_CONFIG_HOME` is set to an absolute path | `$XDG_CONFIG_HOME/workbay/config.toml` |
| `XDG_CONFIG_HOME` is unset, empty, or relative | `~/.config/workbay/config.toml` |
| Neither `XDG_CONFIG_HOME` nor `HOME` is an absolute path | Error: `cannot locate the configuration file` |

Relative and empty values are ignored because the XDG base directory
specification requires that for `XDG_CONFIG_HOME`, and because resolving either
one against the working directory would put a configuration file inside a bay,
which is a directory that later commands archive.

## Format

TOML. Unknown settings are ignored, so a configuration file written for a
newer `bay` still loads in an older one. `bay config update` keeps those
unknown settings when it rewrites the file, re-serialised after the documented
scalar settings and before any `project_library` tables, so updating with an
older `bay` does not drop a newer setting. Every
setting is optional and every setting has a default, so an empty file and a
missing file both load a usable configuration.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `workbays_root` | `~/workbays` | The directory that holds bays |
| `archive_retention_days` | `30` | How many days `bay prune` keeps archived bays |
| `project_library` | empty | Project libraries searched by `bay add`, listed by `bay projects`, and updated by `bay libraries update` |
| `library_update_threads` | `5` | How many projects `bay libraries update` updates at once |
| `library_update_failure_threshold` | `4` | How many failed projects stop `bay libraries update` starting new ones |
| `cd_after_create` | `false` | Whether `bay create` moves the shell into the bay it created |
| `cd_after_restore` | `false` | Whether `bay restore` moves a shell that is not inside the archive entry into the bay it restored |
| `cd_after_close` | `true` | Whether `bay close` moves the shell out of a bay it archived from under it |
| `cd_after_close_target` | `~` | The directory `bay close` moves the shell into |
| `check_installed_skills` | `true` | Whether `bay create` checks the installed skill stubs and warns about them |

A setting written in the file replaces its default. `bay config show` reports
the effective value and whether the file set it or it came from the default, so
a consumer never has to know the defaults itself. That distinction is part of
the behaviour of `cd_after_close`, not only of what the command reports. A path
that needs the home directory is reported as written when it cannot be expanded.
A setting can also govern less than its name suggests, and `bay config show`
reports the value rather than the scope: `check_installed_skills` is about the
automatic check `bay create` makes, not about the `bay skills` commands, which
work on the store whether it is set or not.
Settings are added as features need them: per-library properties are one
anticipated example.

### `archive_retention_days`

How many days `bay prune` keeps archived bays before removing them:

```toml
archive_retention_days = 30
```

The value must be a positive whole number of days; zero is rejected with an
error naming the setting, and a negative or non-integer value is a TOML parse
failure. The default is 30, and `bay prune --days <N>` overrides the setting for
one run.

Only `bay prune` reads the setting. No other command prunes archived bays
automatically, and changing the setting deletes nothing until `bay prune` runs.
Age comes from each archived bay's manifest `archived_at`, not from the archive
directory name; `bay prune` reports and keeps entries whose manifest records no
valid archive date.

### `project_library`

An array of tables, searched in the order written:

```toml
[[project_library]]
path = "~/src"

[[project_library]]
path = "~/src/z"
```

Each entry names one project library, a directory of checkouts. A library can
be a working area kept by hand, as `~/src` usually is, or one maintained
pristine by other tooling; both are read the same way. `bay add <name>` looks
for `<path>/<name>` in each library in turn and takes the first that is a
repository, so only one level below each library is considered. `bay projects`
lists every checkout in those libraries, marking a later library's checkout of
the same name as shadowed by the earlier one. A library directory configured
more than once, including through a symlink alias to the same directory, is
read once at its first configured path. `bay libraries update` fetches each
checkout it attempts with an `origin` in those libraries, stopping fresh starts
at `library_update_failure_threshold` unless `--continue-on-failure` is given,
and fast-forwards its default branch when that is safe. It accepts
`--library <path>` to restrict the run to configured paths. A library that does
not exist is skipped, which lets one configuration work on a machine where not
every library is present.

An entry is a table rather than a bare path because each library gains
properties of its own as features land. Today the only property is `path`, and
an entry without one is an error that names its position. Libraries have no
configured names yet, so `--library` selects them by path.

The default is no libraries at all, so `bay add <name>` reports that none is
configured rather than searching anywhere, and `bay projects` reports an empty
listing.

### `library_update_threads`

How many projects `bay libraries update` updates at once:

```toml
library_update_threads = 5
```

The value must be a positive whole number of worker threads. Zero is rejected
with an error naming the setting, and a negative or non-integer value is a TOML
parse failure. The default is 5, and `bay libraries update --threads <N>`
overrides it for one run. Updates run on a bounded worker pool of at most this
many threads while project discovery remains sequential. Each distinct checkout
is touched once.

### `library_update_failure_threshold`

How many failed projects `bay libraries update` allows before it stops starting
new ones:

```toml
library_update_failure_threshold = 4
```

The value must be a positive whole number of projects. Zero is rejected with an
error naming the setting, and a negative or non-integer value is a TOML parse
failure. The default is 4. Only touched projects whose status is `failed` count
toward the threshold; `updated`, `up_to_date`, `fetched`, and `skipped` do not.
When the cumulative failure count reaches the threshold, update stops scheduling
fresh projects, lets in-flight projects finish and report, reports the
threshold that triggered the abort and the number of projects not attempted on
stderr, and exits nonzero. In-flight failures can raise the touched failed
count above the threshold; the human summary and JSON `failed_count` keep the
actual touched count. The same threshold behavior applies regardless of the
configured thread count. `bay libraries update --continue-on-failure` disables
the abort for one run, attempting every project and keeping the existing
failure exit behavior.

### `cd_after_create`

Whether `bay create` moves the shell into the bay it created, which is the
thing `bay cd` does for a bay that already exists:

```toml
cd_after_create = true
```

The move needs the [shell integration](shell-integration.md), so this is a
preference rather than a capability. A run without the integration still
creates the bay and warns that the shell did not move, naming the bay it
created. `bay create --cd` asks for the move for one run and `bay create
--no-cd` declines it, so a configured default can be overridden either way
without editing the file. The two flags together are refused as a malformed
command.

The default is `false`, so a shell stays where it is after `bay create` until
the setting or the flag asks otherwise.

### `cd_after_restore`

Whether `bay restore` moves the shell into the bay it restored:

```toml
cd_after_restore = true
```

It works the way `cd_after_create` does, for a command that brings an existing
bay back rather than making a new one. The move needs the [shell
integration](shell-integration.md), so a run without it still restores the bay
and warns that the shell did not move, naming the bay it restored. `bay restore
--cd` asks for the move for one run and `bay restore --no-cd` declines it. The
two flags together are refused as a malformed command.

This setting governs the move into a bay the shell was **not** standing in. A
shell whose working directory is inside the archive entry follows the bay when
the restore renames that entry, whatever this setting says, because the
directory it holds no longer exists and the bay's live directory is exactly
where it belongs. That repair is declined only by `--no-cd`, and the warning it
prints when the shell cannot move names where the bay went.

The default is `false`, so a shell somewhere else stays where it is after `bay
restore` until the setting or the flag asks otherwise.

### `cd_after_close`

Whether `bay close` moves the shell out of a bay it archived from under it:

```toml
cd_after_close = true
```

A bay is archived by renaming its directory, so a shell whose working directory
is inside one keeps that directory, now below the archive, and everything it
writes lands there. When a close would leave a shell behind, `bay close` asks the
shell to change into [`cd_after_close_target`](#cd_after_close_target). A shell
somewhere else is left alone, because there is nothing to leave: no move is
asked for even when this setting or `--cd` asks for one.

The default is `true`, and the move needs the [shell
integration](shell-integration.md). A run without the integration still
archives the bay and warns that the working directory now points into the
archive, naming where the shell belongs. Naming this setting in the file, rather
than leaving the default in place, also makes the command report why the shell
could not be moved, which is what `bay close --cd` does for one run.
`bay close --no-cd` declines the move, and the two flags together are refused as
a malformed command.

The difference between the default and the same value written down is the reason
`bay config show` marks every setting with where it came from: `cd_after_close
(default): true` and `cd_after_close (set): true` both move the shell, and only
the second also reports a shell it could not move.

### `cd_after_close_target`

The directory `bay close` moves the shell into, which defaults to `~`:

```toml
cd_after_close_target = "~/src"
```

It is a path setting, so an absolute path, `~`, or one starting with `~/` is
accepted. The directory must exist when the move happens: a target that is
missing is reported, and no move is asked for rather than a `cd` the shell would
fail at under the command's own output. When the target cannot be used, the
warning that says where the shell belongs names the home directory instead, so
it never points at a directory the command has just rejected. Setting the target
changes where the shell goes, not whether it is moved, which is what
`cd_after_close` decides.

### `check_installed_skills`

Whether `bay create` checks the skill stubs installed in the default store,
`~/.agents`, and warns about each one that is not the stub the running `bay`
bundles:

```toml
check_installed_skills = false
```

A stub records a revision, not the guidance, so it cannot go stale in content.
What it can do is fall behind or run ahead of the binary: an older stub asks for
`bay skills update`, a newer one was written by a newer `bay`, and an
unrecognised one means the store was changed outside `bay`. The warning says
which of those happened. It goes to stderr, so `bay create --json` still writes
only JSON to stdout, and it never fails the create.

The setting governs that automatic check and nothing else. `bay skills list`,
`bay skills status`, `bay skills get`, `bay skills install`, `bay skills
update`, and `bay skills remove` read and write the store whatever it says,
because each of them was asked for directly, and a run of `bay skills status`
reports what is installed just as it does with the check on. Turning the
setting off is for a machine that keeps its stubs somewhere else, or that has
decided to pin them, so that `bay create` does not read a store it has no
interest in.

The default is `true`, so a stub installed by another version of `bay` is
reported after a create until it is refreshed or the setting is turned off.

### Path syntax

Path settings accept an absolute path, or one that starts with `~` or `~/`,
which expands to the home directory. This applies to every path in
`project_library` as well as to `workbays_root`. An empty value is rejected.
Relative paths are rejected because they would resolve against the working
directory, which is a bay that a later command may archive. `~user` forms are
rejected rather than silently left unexpanded, because `bay` has no account
lookup and a path that quietly means something else is worse than an error.

### Defaults

`workbays_root` defaults to `~/workbays`. A leading `~` is expanded while the
configuration is loaded when `HOME` is an absolute path. When `HOME` is empty
or relative the setting is kept as written, so reading the configuration still
succeeds and `bay config show` reports `~/workbays` and marks it as unexpanded.
A command that needs a directory, such as `bay create`, then fails with
`workbays_root uses ~ but HOME is not set to an absolute path` rather than
resolving against its working directory.

## Loading

| Situation | Result |
|---|---|
| File absent | Defaults, no error |
| File empty | Defaults, no error |
| File valid, settings unknown | Defaults for the known settings, unknowns ignored |
| File unreadable or invalid TOML | Error naming the path and the parse failure |
| Path cannot be resolved | Error naming the missing environment variables |
| Path setting is empty | Error naming the setting |
| Path setting is relative | Error naming the setting and the path |
| Path setting uses `~user` | Error explaining that only a leading `~` is supported |
| Library entry without a path | Error naming the setting and the entry's position |
| `archive_retention_days` is zero | Error naming the setting |
| `library_update_threads` or `library_update_failure_threshold` is zero | Error naming the setting |
| Path setting uses `~`, `HOME` unusable | Kept as written; commands that need a directory fail naming the setting |

`bay` does not create the configuration file on first run. Reading a command
must not change what is on disk.

A parse error is the one failure that spans several lines: the first line names
the file, and the rest repeats the offending TOML with a caret at the failure so
a person can find it. Every other failure `bay` reports itself is a single
`bay: ` line on stderr, with nothing written to stdout. A stdout that closes
underneath a command, as in `bay config show | head -1`, is not covered; writing
output through a locked handle that reports the failure arrives with the first
command whose output is long enough for it to matter.

## Commands

### `bay config init`

Writes a starter configuration file containing the comment block that explains
the library and that every setting is optional, with a commented example of
`workbays_root`, of `archive_retention_days`, of `library_update_threads`, of
`library_update_failure_threshold`, of `cd_after_create`, of
`cd_after_restore`, of `cd_after_close`, of `cd_after_close_target`, of
`check_installed_skills`, and of a `project_library` entry. It creates missing
directories. It refuses to overwrite an existing file and exits with an error
that names the file.

`--json` prints the path it created:

```json
{
  "path": "/home/woba/.config/workbay/config.toml"
}
```

### `bay config update`

Rewrites the user configuration from the current template. Every setting the
existing file names is written into its documented place as an active line,
including a setting whose value equals its default, because writing a setting
is what marks it as set. A path setting keeps the spelling the file used, such
as a leading `~`, rather than the expanded path. `project_library` entries keep
their order and any fields they carry. Settings the current version does not
recognise are re-serialised after the documented scalar settings and before
any `project_library` tables, so they stay top-level, under a comment explaining
that they are kept. Custom comments and formatting from the
existing file are deliberately replaced by the template.

The existing file is parsed and validated before anything is printed or
written, so an invalid or missing file is never replaced; a missing file is an
error pointing at `bay config init`. The new file is written to a temporary
sibling and renamed into place, an existing target keeps its permissions, and a
symbolic link is refused rather than replaced.

`--print` prints the updated configuration instead of writing it. `--json` with
`--print` reports the rendered text in a `config` field:

```json
{
  "config": "# Workbay user configuration.\n..."
}
```

`--output-file <path>` writes the updated configuration to that path instead of
the user configuration file. Its parent directory must already exist. `--print`
and `--output-file` cannot be combined. Without `--print`, `--json` reports
the file that was written:

```json
{
  "path": "/home/woba/.config/workbay/config.toml"
}
```

### `bay config show`

Prints the effective path and settings. A configuration file that was not
found is marked `(not found, using defaults)`. Every setting is marked `(set)`
when the file named it and `(default)` when it fell back to the default. A path
that could not be expanded is marked `(unexpanded: HOME is not set to an
absolute path)`.

```console
$ bay config show
config file: /home/woba/.config/workbay/config.toml (not found, using defaults)
workbays_root (default): /home/woba/workbays
archive_retention_days (default): 30
project_library (default): (none)
library_update_threads (default): 5
library_update_failure_threshold (default): 4
cd_after_create (default): false
cd_after_restore (default): false
cd_after_close (default): true
cd_after_close_target (default): /home/woba
check_installed_skills (default): true
```

With libraries configured, each is listed in the order it is searched:

```console
$ bay config show
config file: /home/woba/.config/workbay/config.toml
workbays_root (default): /home/woba/workbays
archive_retention_days (default): 30
project_library (set):
  - /home/woba/src
  - /home/woba/src/z
library_update_threads (default): 5
library_update_failure_threshold (default): 4
cd_after_create (default): false
cd_after_restore (default): false
cd_after_close (default): true
cd_after_close_target (default): /home/woba
check_installed_skills (default): true
```

When the home directory is unusable, the setting is shown as written:

```console
$ bay config show
config file: /home/woba/.config/workbay/config.toml (not found, using defaults)
workbays_root (default): ~/workbays (unexpanded: HOME is not set to an absolute path)
archive_retention_days (default): 30
project_library (default): (none)
library_update_threads (default): 5
library_update_failure_threshold (default): 4
cd_after_create (default): false
cd_after_restore (default): false
cd_after_close (default): true
cd_after_close_target (default): ~ (unexpanded: HOME is not set to an absolute path)
check_installed_skills (default): true
```

`--json` prints the same information for tools:

```json
{
  "path": "/home/woba/.config/workbay/config.toml",
  "present": true,
  "set": [
    "project_library"
  ],
  "config": {
    "workbays_root": "/home/woba/workbays",
    "archive_retention_days": 30,
    "project_library": [
      "/home/woba/src"
    ],
    "library_update_threads": 5,
    "library_update_failure_threshold": 4,
    "cd_after_create": false,
    "cd_after_restore": false,
    "cd_after_close": true,
    "cd_after_close_target": "/home/woba",
    "check_installed_skills": true
  }
}
```

`path` is where `bay` looked, whether or not the file existed. `present` says
whether it existed. `set` names the settings the file named, in the order the
human form lists them; every setting it does not name came from the default.
`config` holds the effective settings with defaults applied, so a consumer never
has to know the defaults itself. `project_library`
is in the order the libraries are searched, and is empty when none are
configured. A path setting
that could not be expanded is reported as written, for example `~/workbays`
when `HOME` is unusable; consumers that need a filesystem path must expand a
leading `~` themselves or use the command that needs the path. The human form
marks an unexpanded value. `path` and the path settings are rendered lossily
when they are not valid UTF-8, so `--json` succeeds wherever the human form
does.

This JSON shape is part of the integration contract, alongside each command's
`--json` output and the manifest. Fields may be added, so consumers must ignore
keys they do not recognise; existing fields are not renamed or removed, which
would be a breaking change.

## Deferred

These are deliberately absent until something needs them:

- **`bay config set`.** A command that edits the file in place needs decisions
  about preserving comments and formatting before it can be written;
  `bay config update` replaces comments with the current template.
- **`bay config validate`.** Reporting unknown settings explicitly is not
  implemented; today they are ignored so a newer file still loads in an older
  binary.
- **Per-setting provenance.** `config show` reports effective values, not which
  of them came from the file and which are defaults.
- **User-facing reference.** The landing page names the two commands. A full
  reference table of settings, with `docs/user/` as its home, arrives with the
  first settings that need more explanation than this document gives.
