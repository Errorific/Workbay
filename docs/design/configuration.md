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
newer `bay` still loads in an older one. Every setting is optional and every
setting has a default, so an empty file and a missing file both load a usable
configuration.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `workbays_root` | `~/workbays` | The directory that holds bays |

A setting written in the file replaces its default. `bay config show` reports
the effective value, so a consumer never has to know the defaults itself. A
path that needs the home directory is reported as written when it cannot be
expanded. Settings are added as features need them: a store location when
store-backed adding lands, and archive retention with archive purging.

### Path syntax

Path settings accept an absolute path, or one that starts with `~` or `~/`,
which expands to the home directory. An empty value is rejected. Relative
paths are rejected because they would resolve against the working directory,
which is a bay that a later command may archive. `~user` forms are rejected
rather than silently left unexpanded, because `bay` has no account lookup and a
path that quietly means something else is worse than an error.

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
the location and that every setting is optional, with a commented example of
`workbays_root`. It creates missing directories. It refuses to overwrite an
existing file and exits with an error that names the file.

`--json` prints the path it created:

```json
{
  "path": "/home/woba/.config/workbay/config.toml"
}
```

### `bay config show`

Prints the effective path and settings. A configuration file that was not
found is marked `(not found, using defaults)`. A path that could not be
expanded is marked `(unexpanded: HOME is not set to an absolute path)`.

```console
$ bay config show
config file: /home/woba/.config/workbay/config.toml (not found, using defaults)
workbays_root: /home/woba/workbays
```

When the home directory is unusable, the setting is shown as written:

```console
$ bay config show
config file: /home/woba/.config/workbay/config.toml (not found, using defaults)
workbays_root: ~/workbays (unexpanded: HOME is not set to an absolute path)
```

`--json` prints the same information for tools:

```json
{
  "path": "/home/woba/.config/workbay/config.toml",
  "present": false,
  "config": {
    "workbays_root": "/home/woba/workbays"
  }
}
```

`path` is where `bay` looked, whether or not the file existed. `present` says
whether it existed. `config` holds the effective settings with defaults
applied, so a consumer never has to know the defaults itself. A path setting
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

- **`bay config set`.** A command that edits the file needs decisions about
  preserving comments and formatting before it can be written.
- **`bay config validate`.** Reporting unknown settings explicitly is not
  implemented; today they are ignored so a newer file still loads in an older
  binary.
- **Per-setting provenance.** `config show` reports effective values, not which
  of them came from the file and which are defaults.
- **User-facing reference.** The landing page names the two commands. A full
  reference table of settings, with `docs/user/` as its home, arrives with the
  first settings that need more explanation than this document gives.
