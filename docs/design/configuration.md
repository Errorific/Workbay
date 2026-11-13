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

No settings exist yet. They are added as features need them: the store
location, the bay and archive roots, and archive retention arrive with the
commands that use them. When a setting lands, this document gains a reference
table and the seeded file gains a commented example.

## Loading

| Situation | Result |
|---|---|
| File absent | Defaults, no error |
| File empty | Defaults, no error |
| File valid, settings unknown | Defaults for the known settings, unknowns ignored |
| File unreadable or invalid TOML | Error naming the path and the parse failure |
| Path cannot be resolved | Error naming the missing environment variables |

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
the location and that every setting is optional. It creates missing
directories. It refuses to overwrite an existing file and exits with an error
that names the file.

`--json` prints the path it created:

```json
{
  "path": "/home/woba/.config/workbay/config.toml"
}
```

### `bay config show`

Prints the resolved path and the resolved settings. A file that was not found is
marked `(not found, using defaults)`; a file that was found is not annotated
further. With no settings defined the output is the path alone.

`--json` prints the same information for tools:

```json
{
  "path": "/home/woba/.config/workbay/config.toml",
  "present": true,
  "config": {}
}
```

`path` is where `bay` looked, whether or not the file existed. `present` says
whether it existed. `config` holds the resolved settings with defaults applied,
so a consumer never has to know the defaults itself. `path` is rendered lossily
when the location is not valid UTF-8, so `--json` succeeds wherever the human
form does.

This JSON shape is part of the integration contract, alongside each command's
`--json` output and the manifest. Fields may be added, so consumers must ignore
keys they do not recognise; existing fields are not renamed or removed, which
would be a breaking change.

## Deferred

These are deliberately absent until something needs them:

- **Setting values.** Every setting arrives with the command that reads it.
- **`bay config set`.** A command that edits the file needs decisions about
  preserving comments and formatting before it can be written.
- **`bay config validate`.** Reporting unknown settings explicitly belongs with
  the first set of real settings, so the report has something to say.
- **Path syntax.** Whether values accept `~` and whether relative paths are
  rejected arrives with the first path setting. The working assumption is that
  `~` expands and relative paths are an error.
- **User-facing reference.** The landing page names the two commands. A full
  reference table of settings, with `docs/user/` as its home, arrives with the
  first settings.
