# Agent guidance

Workbay ships two kinds of agent guidance: the `AGENTS.md` seeded into each bay
and the skills bundled into the `bay` binary. This document covers what each
contains, where it lives, how it is installed and updated, and why a bay does not
carry its own copy of a skill.

## The instructions seeded into a bay

`bay create` writes `AGENTS.md` into the new bay's root. The text primes an agent
that starts there:

- This directory is a workbay, not a git repository.
- `workbay.json` is bay state; project checkouts sit beside it.
- Notes and scratch output belong in the bay root; project work belongs in the
  project checkouts.
- Do not write to a project library, another bay, or the archive.
- Project instructions apply inside their project.
- Load the `working-in-a-bay` skill with `bay skills get working-in-a-bay`, which
  is the playbook for working here; the `workbay` skill documents every command.
- Do not close the bay. Creating, closing, restoring, and configuring this bay
  are decisions for whoever manages bays, made after work is pushed.

The text is one asset, `assets/agent-instructions.md`, embedded into the binary.
It does not name the bay, so it is the same in every bay. A configuration setting
will later replace it with a user's own file; a bay does not store a copy that
could drift from that setting.

The instructions are written before the manifest. The manifest is the commit
point that makes a directory a bay, so a failure or crash before it leaves a
directory `bay` does not adopt. A failed write removes the directory, as it does
for a failed manifest write.

## The bundled skills

Two skills ship with the binary, one Markdown file each:

| Skill | Kind | Covers |
|---|---|---|
| `workbay` | Reference for the tool | Every command with its flags and semantics, how a command finds its bay, the configuration, skill installation, and the rules that keep work safe |
| `working-in-a-bay` | Conduct inside a bay | Orienting in the bay, deciding which projects the task needs, adding them, working, and handing off without closing the bay |

The two are not one subject divided by audience. `workbay` describes the tool and
applies to every invocation, including the ones an agent makes while working
inside a bay, because `bay add` and `bay status` are run there. `working-in-a-bay`
describes how to behave in the bay and stacks on the tool reference, assuming it
rather than repeating it.

Separating them lets both be complete on their own terms. A tool reference has to
describe every command, including `bay close`, so it cannot protect the one
caller that must not use it. Conduct rules have to be unmissable, and a manual
consulted for syntax is the wrong place for them. Each description then matches
one question: whether a `bay` command is involved, and whether the task is being
done inside a bay. Dividing the guidance by audience instead would leave the
agent inside the bay as a user of the tool that the reference does not address,
even though it runs the commands most often.

The reference is deliberately not a partial disclosure of the command surface.
An agent that runs `bay --help` will find every command anyway, so the skill
documents all of them and states the rules behind them, rather than pretending
some do not exist. `working-in-a-bay` does not repeat the command reference: it
names the commands the agent uses and defers to `bay skills get workbay` for the
rest. Each skill is still self-sufficient for the decisions it covers, because a
bay can load one without the other.

The skills live at `skills/workbay/SKILL.md` and
`skills/working-in-a-bay/SKILL.md` in this repository and are compiled into the
binary with `include_str!`. One Markdown file per skill is enough until a skill
needs references or scripts.

Each skill's frontmatter records that skill's own version, independent of the
`bay` version:

```yaml
---
name: "workbay"
description: "..."
metadata:
  version: "2026.12.02"
---
```

A version changes only when its skill changes, so a point release of `bay` that
does not touch a skill does not require an update. Versions are numeric and
dot-separated so `bay` can order them, and a UTC date is the convention:
`YYYY.MM.DD`, extended to `YYYY.MM.DD.hhmm` when two releases carry the same
date. Components compare numerically, so a version with a time sorts after the
same date without one. A test fails when a bundled skill's version is not
numeric. The version is what `bay create`, `bay skills list`, and
`bay skills update` compare against an installed copy.

Versions are stamped by the change that modifies the skill: it sets the version
it expects the release to carry, and revisions made while that change is under
review do not move it. Cutting a release is described in
[the release guide](../development/releasing.md).

Frontmatter values are one-line scalars. Values containing a colon or other
punctuation that YAML would reinterpret are JSON-quoted, and the reader unescapes
them.

## Where the skills are loaded from

There are two routes:

1. **The user's skill store.** `bay skills install` writes
   `<dir>/skills/<name>/SKILL.md`, defaulting to `~/.agents`. Harnesses that
   read the Agent Skills convention from `.agents` discover it. `bay skills
   update` refreshes installed copies.
2. **The binary.** `bay skills get <name>` prints the embedded copy. The seeded
   `AGENTS.md` tells every agent to use this, so a bay works without a prior
   install and without the harness discovering `.agents`.

`install` and `update` replace a regular skill file atomically with a temporary
file and a rename. A symlinked skill file is written through the link, so a
store managed by a dotfile tool keeps its link.

A bay does not carry its own copy of either skill. A copy per bay would go stale
as soon as a skill changes, and would give the same question two answers. The
binary is the source of truth; installed copies are caches that record the
skill version.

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

Both commands work through the bundled skills in bundle order and stop at the
first failure. A refusal for one skill leaves the skills after it untouched, and
a skill written before the failure stays written, so a partial run is visible
only from the error: nothing is printed for the skills that were reached.
`--force` applies to every skill, so it also gets past a version-downgrade
refusal. It does not replace a file with no readable frontmatter or one with
another name; `bay skills install --force` does that.

The output is one line per skill for a person, and an array of records for
`--json`. `get` prints the raw file without decoration so it can be redirected
or read directly.

## Staleness

An installed skill records its own version. `bay create` checks every bundled
skill in the default store (`~/.agents`) after creating a bay, and warns once for
each skill that differs. Per skill:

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

The warnings go to stderr, so `bay create --json` still writes only JSON to
stdout. They are warnings rather than prompts because `bay create` is expected
to run from a coordinator or another command with no terminal to answer a prompt.

Because `bay skills update` stops at the first refusal, an installed copy that
it refuses blocks the skills after it. A newer copy of one skill can therefore
leave another stale while `bay create` keeps advising `bay skills update`, which
keeps failing. `bay skills update --force` passes the refusal, downgrades the
newer copy, and refreshes the rest.

## Deferred

- A configuration setting that replaces `assets/agent-instructions.md`.
- Backfilling `AGENTS.md` into bays created before this change, and into bays
  restored from archives created before it. Those bays have no instructions and
  nothing adds them.
- Installing into agent-specific directories beyond `~/.agents`, and detecting
  which agents are present.
- Skills with reference files or scripts. The single `include_str!` asset per
  skill is enough for one Markdown file; a larger bundle needs a build step or a
  directory-embedding crate, and scripts need their permissions handled.
- Automatic refresh of installed skills when the binary is upgraded. `bay skills
  update` is explicit.
