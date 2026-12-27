---
title: Update user configuration from the current template
date: 2026-12-28
status: accepted
references:
  - 2026-11-13-store-user-configuration-in-xdg-toml.md
  - ../design/configuration.md
superseded_by: null
---

# Update user configuration from the current template

## Context

`bay config init` writes a fully commented starter file whose examples explain
every setting. Settings have been added since that file landed, so an existing
configuration is missing the documentation for newer settings. A person can add
the missing comments by hand, but that is tedious and easy to get wrong.

The existing configuration is a TOML file that may also name settings from a
newer `bay`, and it may be a symbolic link under dotfile management. Updating it
must not drop values, reorder project libraries, lose settings an older binary
does not recognise, or replace a link. Some users want to review the result or
write it somewhere else instead of replacing the live file.

## Options Considered

### Edit the existing file in place with a comment-preserving parser

- Pros
  - Keeps custom comments and formatting.
  - Changes only the lines for new settings.
- Cons
  - The template's documentation still does not reach a file that already has
    its own comments and layout, which is the problem being solved.
  - Adds a formatting-preserving dependency and logic for merging template
    sections into arbitrary user layout.

### Rewrite from the template and carry the values forward

- Pros
  - Every update produces the current documented layout with no merge logic.
  - Parsing into values and writing them into structured template slots avoids
    fragile text matching.
  - Unknown settings can be carried forward as TOML values at the end.
- Cons
  - Custom comments and formatting are deliberately lost.
  - Unknown settings are re-serialised rather than copied byte for byte, so
    their ordering and formatting can change while their values do not.
  - Writing through a symbolic link would silently detach a dotfile-managed
    config unless refused.

## Decision

`bay config update` rewrites the configuration from the current template. It
parses the existing file, validates it through the normal loading rules, and
writes every named setting into its documented place as an active line,
including values equal to defaults. Path settings keep their written form so a
leading `~` is preserved, and `project_library` entries keep their order and
fields. Settings the template does not recognise are re-serialised after the
documented scalar settings and before any `project_library` tables, so they
stay top-level, under a comment. Custom comments are replaced.

The existing file must exist and be valid; a missing file points at
`bay config init`, and validation completes before any output or write. A
replace is written to a temporary sibling, renamed into place, and keeps the
existing file's permissions. Symbolic links are refused instead of replaced.
`--print` prints the updated text instead of writing, with `--json` returning
it in a `config` string field. `--output-file <path>` writes to another path
whose parent directory must exist, and cannot be combined with `--print`.
Without `--print`, `--json` reports the written `path`.

## Consequences

- Updating brings a file's documentation up to the current template without
  touching the values a person configured or the library search order.
- A newer setting survives an update run by an older `bay`, because unknown
  settings are kept rather than dropped.
- Custom comments are lost on update, and unknown settings are rendered rather
  than preserved byte for byte. `--print` and `--output-file` give a way to
  inspect or redirect the result, including for a symlinked configuration.
- This resolves part of the deferred `bay config set` question in
  [Configuration](../design/configuration.md): updating the file is not
  comment-preserving, while editing individual settings in place remains
  deferred.
