---
title: Store user configuration in an XDG TOML file
date: 2026-11-13
status: accepted
references:
  - ../design/configuration.md
superseded_by: null
---

# Store user configuration in an XDG TOML file

## Context

`bay` needs settings that belong to a person rather than to a bay, starting with
where the store of pristine checkouts lives and where bays and their archive
live. Those settings cannot go in the manifest: the manifest describes one bay
and the safety check treats it as untrusted input, since an agent inside the bay
can edit it.

Two choices follow. Where does the file live, and what is it written in? The
file has to suit someone changing a path by hand, work the same way on macOS and
Linux, and not require Workbay-specific setup when someone installs the
binary.

## Options Considered

### `$XDG_CONFIG_HOME/workbay/config.toml`, resolved by hand

- Pros: the same path on macOS and Linux, so documentation and
  instructions are not split per platform.
  - `XDG_CONFIG_HOME` gives tests a way to point every command at a temporary
    directory, which is what keeps tests away from a real store, bay, or
    archive.
  - Roughly ten lines of code and no dependency.
- Cons: ignores the platform conventions a macOS user might expect from a
  native application.
  - Does not cover Windows, which `bay` does not target.

### The `directories` or `etcetera` crate

- Pros: handles platform conventions and edge cases without local code.
- Cons: `directories` resolves to `~/Library/Application Support/workbay` on
  macOS, which is the right place for an application bundle and an awkward place
  for a file a person edits. `etcetera` can be asked for the XDG layout on every
  platform, but that is the hand-written behaviour with a dependency attached.
  Neither improves on the ten lines it replaces.

### A dotfile in the home directory, such as `~/.bayrc`

- Pros: trivially discoverable and no environment variables involved.
- Cons: adds clutter to the home directory, has no defined location for
  anything else `bay` might need to store, and gives tests no override other
  than rewriting a real home directory.

### TOML

- Pros: designed to be written by hand, supports comments, has no significant
  whitespace or trailing-comma traps, and the `toml` crate is the conventional
  choice in Rust, so it stays maintainable by whoever inherits this.
- Cons: one more parser than a format already in the dependency tree.

### JSON

- Pros: no extra dependency, since `--json` output needs `serde_json` anyway.
- Cons: no comments, so a seeded file cannot explain itself. A single missing
  comma makes the file unreadable with a poor error, which is a bad trade for a
  file people edit by hand.

### YAML

- Pros: comments and fairly pleasant for nested settings.
- Cons: significant whitespace and a specification with more variety than
  `bay` needs. The failure modes are worse than TOML's for no benefit.

## Decision

Configuration lives in a single TOML file at
`$XDG_CONFIG_HOME/workbay/config.toml`, falling back to
`~/.config/workbay/config.toml` when `XDG_CONFIG_HOME` is unset or not an
absolute path. `bay` resolves the path itself rather than through a crate,
because the XDG layout is what is wanted on both supported platforms.

The directory is named after the project, `workbay`, not the binary, `bay`, so
it matches the crate, the repository, and every document that refers to the
project. Users type `bay`; they do not name things with it.

## Consequences

- Every command has one predictable file to read, and tests set
  `XDG_CONFIG_HOME` to a temporary directory instead of reaching for a real
  configuration.
- A macOS user looking in `~/Library` will not find the file. It is documented
  in [Configuration](../design/configuration.md) instead.
- Settings that `bay` writes, as opposed to settings a person writes, do not
  belong here. Anything mutable stays on the filesystem or in a bay's manifest.
- Adding a setting is a change to `Config`, its default, and the seeded template
  in one place, so the file grows with the features that need it.
