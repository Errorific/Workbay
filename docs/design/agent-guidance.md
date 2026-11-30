# Agent guidance

Workbay ships two kinds of agent guidance: the `AGENTS.md` seeded into each bay
and the `workbay` skill bundled into the `bay` binary. This document covers what
each contains, where it lives, how it is installed and updated, and why a bay
does not carry its own copy of the skill.

## The instructions seeded into a bay

`bay create` writes `AGENTS.md` into the new bay's root. The text primes an agent
that starts there:

- This directory is a workbay, not a git repository.
- `workbay.json` is bay state; project checkouts sit beside it.
- Notes and scratch output belong in the bay root; project work belongs in the
  project checkouts.
- Do not write to a project library, another bay, or the archive.
- Project instructions apply inside their project.
- Do not close the bay; the coordinator archives it after work is pushed.
- Load the `workbay` skill with `bay skills get workbay`.

The text is one asset, `assets/agent-instructions.md`, embedded into the binary.
It does not name the bay, so it is the same in every bay. A configuration setting
will later replace it with a user's own file; a bay does not store a copy that
could drift from that setting.

The instructions are written before the manifest. The manifest is the commit
point that makes a directory a bay, so a failure or crash before it leaves a
directory `bay` does not adopt. A failed write removes the directory, as it does
for a failed manifest write.

## The bundled skill

The skill lives at `skills/workbay/SKILL.md` in this repository and is compiled
into the binary with `include_str!`. It is one Markdown file, which is enough
until a skill needs references or scripts.

The frontmatter records the skill's own version, independent of the `bay`
version:

```yaml
---
name: "workbay"
description: "..."
metadata:
  version: "2026.11.30"
---
```

The version changes only when the skill changes, so a point release of `bay` that
does not touch the skill does not require an update. It is numeric and
dot-separated so `bay` can order versions; a date is the convention. A test
fails when a bundled skill's version is not numeric. The version is what
`bay create`, `bay skills list`, and `bay skills update` compare against an
installed copy.

Frontmatter values are one-line scalars. Values containing a colon or other
punctuation that YAML would reinterpret are JSON-quoted, and the reader unescapes
them.

## Where the skill is loaded from

There are two routes:

1. **The user's skill store.** `bay skills install` writes
   `<dir>/skills/workbay/SKILL.md`, defaulting to `~/.agents`. Harnesses that
   read the Agent Skills convention from `.agents` discover it. `bay skills
   update` refreshes an installed copy.
2. **The binary.** `bay skills get workbay` prints the embedded copy. The seeded
   `AGENTS.md` tells every agent to use this, so a bay works without a prior
   install and without the harness discovering `.agents`.

`install` and `update` replace a regular skill file atomically with a temporary
file and a rename. A symlinked skill file is written through the link, so a
store managed by a dotfile tool keeps its link.

A bay does not carry its own copy of the skill. A copy per bay would go stale as
soon as the skill changes, and would give the same question two answers. The
binary is the source of truth; installed copies are caches that record the skill
version.

## Commands

| Command | Purpose |
|---|---|
| `bay skills list [--dir DIR] [--json]` | List bundled skills, their versions, and whether each is installed |
| `bay skills get <name> [--json]` | Print a bundled skill, frontmatter included |
| `bay skills install [--dir DIR] [--force] [--json]` | Write every bundled skill into a skill store |
| `bay skills update [--dir DIR] [--force] [--json]` | Refresh installed skills; refuse a newer installed skill without `--force` |

`--dir` is the root of the skill store, not the `skills` directory inside it. A
value must be absolute or start with `~`; a relative path is rejected because a
subcommand runs with its working directory in a bay that may later be archived.
`~` expands against `HOME`.

`install` writes a skill only when it is absent or different. Without `--force`,
a different file at the managed path is an error rather than being overwritten.
`update` refreshes a skill whose frontmatter name is the bundled one. It refuses
a file with no readable frontmatter; `install --force` is the way to replace
that. It also refuses to replace an installed skill whose version is newer than
the bundled one unless `--force` is given. A missing or non-numeric installed
version is not treated as newer.

The output is one line per skill for a person, and an array of records for
`--json`. `get` prints the raw file without decoration so it can be redirected
or read directly.

## Staleness

An installed skill records its own version. `bay create` checks the default store
(`~/.agents`) after creating a bay:

- No installed skill: no warning. The bay's `AGENTS.md` still loads the skill
  with `bay skills get`, so nothing is broken.
- Installed skill whose version is older than the bundled version: a warning on
  stderr names both versions and the running `bay` version, and asks for
  `bay skills update`.
- Installed skill whose version is newer than the bundled version: a warning
  names both versions and the running `bay` version, says it was installed by a
  newer version of `bay`, and asks for `bay skills update --force` to downgrade
  it.
- Installed skill with the same version but different content: a warning says it
  differs from the bundled copy and asks for `bay skills update`.
- Installed file with no version: a warning says it records no version and
  names the bundled version, and asks for `bay skills update`.
- Installed file with a non-numeric version: a warning says the version cannot
  be compared and asks for `bay skills update`.
- Installed file with no readable frontmatter or a different name: a warning
  asks for `bay skills install --force`.

The warning goes to stderr, so `bay create --json` still writes only JSON to
stdout. It is a warning rather than a prompt because `bay create` is expected to
run from a coordinator or another command with no terminal to answer a prompt.

## Deferred

- A configuration setting that replaces `assets/agent-instructions.md`.
- Backfilling `AGENTS.md` into bays created before this change, and into bays
  restored from archives created before it. Those bays have no instructions and
  nothing adds them.
- Installing into agent-specific directories beyond `~/.agents`, and detecting
  which agents are present.
- Skills with reference files or scripts. The single `include_str!` asset is
  enough for one Markdown file; a larger bundle needs a build step or a
  directory-embedding crate, and scripts need their permissions handled.
- Automatic refresh of installed skills when the binary is upgraded. `bay skills
  update` is explicit.
