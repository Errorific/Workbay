---
title: Record bay purpose as a summary and description
date: 2026-12-26
status: accepted
references:
  - 2026-11-16-locate-bays-by-a-manifest-in-each-bay.md
  - 2026-11-18-name-bays-by-their-directory.md
  - 2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md
  - ../design/bays.md
superseded_by: null
---

# Record bay purpose as a summary and description

## Context

A bay's name is chosen before the task is understood, and its directory name is
deliberately not mutable. A person scanning `bay list` therefore has no quick
answer to what each bay is for, and someone opening a bay has no place to find
or leave the longer context behind the task.

Those are two different needs. A listing needs a short label that can be
scanned and truncated without losing its point. A person or agent reading a bay
needs the fuller intent, including boundaries and context that would overwhelm
a listing. A single free-form description has to compromise between the two.

Summary and description are intent, not facts derivable from the disk. Earlier
manifest decisions established the manifest as the bay marker holding identity
and dates, with only facts the disk cannot answer. The naming decision narrowed
that to `version`, `created_at`, and `archived_at` and nothing else. Storing
descriptive fields there extends that contract and makes the manifest mutable.
Coordinating those writes is recorded separately in
[Serialize manifest writes with a sidecar lock](2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md).

## Options Considered

### One `describe` field and command

- Pros: one concept to learn, with one piece of text to read and write.
- Cons: a listing must either show arbitrary prose, truncate it at a point the
  author did not choose, or omit it. Validation cannot serve both a short
  single-line label and multiline context. The command also hides whether the
  caller means the listing label or the full intent.

### Two fields stored in separate files

- Pros: the manifest stays a marker with dates, and descriptions can be edited
  directly as text files.
- Cons: splits day-to-day bay information across additional files. Every
  listing reads extra files, external tools need another file contract, and
  updating a description cannot be atomic with any manifest update.

### Two fields in the manifest

- Pros: summary and description travel with the bay identity through archive,
  restore, and prune. Tools that already read the manifest get both fields
  through the same contract, and the description remains inspectable with
  `cat` or `jq`.
- Cons: makes the manifest a mutable shared record and introduces a write race
  with `bay close` and `bay restore`. Hand-edited values also need defensive
  validation because the manifest remains a plain readable file.

## Decision

Store two optional fields in `workbay.json`: `summary` and `description`. Unset
fields are omitted from serialization. `summary` is trimmed, is single line,
rejects empty values, control characters, and Unicode line or paragraph
separators, and is limited to 180 Unicode characters. `description` is trimmed,
rejects empty values and control characters other than newline and tab, and has
no length limit. The manifest version remains 1 because the fields are optional
and older binaries preserve unknown fields. Stored values are validated against
their trimmed form; hand-edited values that are empty, untrimmed, too long, or
contain disallowed characters warn on stderr, while readers expose trimmed
usable values and treat whitespace-only values as unset.

Users and agents set them through two commands, `bay summary` and
`bay description`, each with a bare getter and `set` and `clear` actions.
`bay create` accepts `--summary` and `--description`, with `--description -`
reading stdin. Values come from arguments or stdin; a set with no argument
reads piped stdin and errors when stdin is a terminal. Getters return the
shared bay JSON record with `--json`, and fail with an error when the field is
unset. `bay list` shows the summary, falling back to the first line of the
description, truncated to 60 characters.

The manifest is the storage location because descriptions are underivable bay
intent. Keeping them with the bay's identity avoids a second contract for
external tools, avoids extra files read on every listing, and lets description
and manifest updates share one atomic record. This extends the manifest
beyond the marker and dates recorded by earlier decisions; it does not by
itself establish that every underivable detail must live in the manifest.

## Consequences

- Listings get a deliberate short label while readers get full context, without
  a single `describe` command having to serve both purposes.
- The manifest is now mutable and its mutations need serialization as recorded
  in [Serialize manifest writes with a sidecar lock](2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md).
- Descriptions travel with the bay into the archive, return on restore, and are
  removed with the bay on prune.
- Hand-edited invalid values remain readable and reported rather than making a
  bay unusable.
- The bundled agent guidance tells agents to maintain descriptions through
  `bay`, not by editing the manifest.
- `bay status` human output remains focused on safety and does not print the
  descriptions. A separate `bay show` overview is deferred.
