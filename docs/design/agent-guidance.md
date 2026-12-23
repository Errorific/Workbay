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
- Do not modify a project library, another bay, or the archive by hand;
  `bay libraries update` is the only command that writes to a library.
- Project instructions apply inside their project.
- Load the `working-in-a-bay` skill with `bay skills get working-in-a-bay`, which
  is the playbook for working here; the `workbay` skill documents the commands
  used to operate a bay, and `workbay-admin` documents setup and maintenance.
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

Three skills ship with the binary. Two have a stub and a guide; the third has a
guide only:

| Skill | Kind | Covers |
|---|---|---|
| `workbay` | Reference for operating a bay (stub) | Every command for creating, adding to, checking, closing, restoring, and pruning a bay, updating project libraries, how a command finds its bay, the `bay skills get` entry point to the other guides, and the rules that keep work safe |
| `working-in-a-bay` | Conduct inside a bay (stub) | Orienting in the bay, deciding which projects the task needs, adding them, working, and handing off without closing the bay or pruning the archive |
| `workbay-admin` | Guide with no stub | Configuration, skill store management, shell integration, and `bay cd` |

The three are not one subject divided by audience. `workbay` describes the
commands used to operate a bay and applies to every invocation, including the
ones an agent makes while working inside a bay, because `bay add` and `bay
status` are run there. `working-in-a-bay` describes how to behave in the bay and
stacks on the tool reference, assuming it rather than repeating it.
`workbay-admin` holds the setup and maintenance commands, which are rarely run
during a task and would otherwise crowd the main guide's 20 KiB cap. It assumes
both of the other guides.

Separating `workbay` from `working-in-a-bay` lets both be complete on their own
terms. A tool reference has to describe `bay close`, so it cannot protect the
one caller that must not use it. Conduct rules have to be unmissable, and a
manual consulted for syntax is the wrong place for them. Dividing the guidance
by audience instead would leave the agent inside the bay as a user of the tool
that the reference does not address, even though it runs the commands most
often. Each description matches one question: whether a bay command is
involved, whether the task is being done inside a bay, or whether setup or
maintenance is needed.

`workbay` is the single entry point. Its command table names every command,
including the ones in `workbay-admin`, and it keeps a short `bay skills get`
section so an agent can walk from the table to the guide that documents a
command. Moving the setup and maintenance commands out keeps the main guide
within the cap without hiding the command surface: an agent that runs
`bay --help` still finds every command, and the table says which guide covers
the others. `working-in-a-bay` does not repeat the command reference: it names
the commands the agent uses and defers to `bay skills get workbay` for the
rest. The two installable skills are self-sufficient for the decisions they
cover, because a bay can load one without the other; `workbay-admin` assumes
them and is reached from them.

Each installable skill has two halves in this repository. The stub is at
`skills/workbay/SKILL.md` or `skills/working-in-a-bay/SKILL.md`, and the guide is
at `assets/skills/workbay.md`, `assets/skills/working-in-a-bay.md`, or
`assets/skills/workbay-admin.md`. They are compiled into the binary with
`include_str!`. `workbay-admin` has no stub; its description lives in the skill
bundle beside its name and its guide is its only asset.

The stub is the whole of an installed copy. It records the skill's `name`, the
`description` that tells an agent when to load it, and a `metadata.version`
revision, and its body tells an agent to run `bay skills get` and follow the
guide that prints:

```yaml
---
name: "workbay"
description: "..."
metadata:
  version: "2"
---
<!-- Installed by bay. Remove it with `bay skills remove`. -->

Run `bay skills get workbay` and follow the guide it prints. ...
```

The guide is the guidance itself: the reference for `workbay`, the conduct
playbook for `working-in-a-bay`, and the setup and maintenance reference for
`workbay-admin`. A guide carries no frontmatter, so a stubbed skill's
`description` has exactly one home in its stub and there is no second copy to
drift. A guide with no stub records its description in the bundle instead. The
guide lives in the running binary, so an installed copy cannot carry guidance a
later release has replaced, and no version comparison has to establish that.

A guide must stay within 20480 bytes (20 KiB), because `bay skills get` prints it
for an agent to read and a harness may truncate a command's output. The cap is
sized against the tightest default command-output window of the harnesses this
project supports; the number and the sources for it are in
[Distributing agent skills from a CLI](../research/agent-skill-distribution.md).
A unit test fails when a guide exceeds the cap, so a change that outgrows it has
to split the guide rather than ship something an agent may only half see.

`metadata.version` is a plain integer revision, not a date. It is bumped by one
whenever the stub text changes, and left alone for revisions made while a change
is under review. It says nothing about how current the guidance is, because the
guide always matches the running binary. The revision exists only so that a stub
written by a newer `bay` is not silently overwritten by an older one.

Frontmatter values are one-line scalars. Values containing a colon or other
punctuation that YAML would reinterpret are JSON-quoted, and the reader unescapes
them.

## Where the skills are loaded from

There are two routes:

1. **The user's skill store.** `bay skills install` writes
   `<dir>/skills/<name>/SKILL.md`, defaulting to `~/.agents`. What it writes is
   the stub. Harnesses that read the Agent Skills convention from `.agents`
   discover it, and the stub sends the agent to `bay skills get`. `bay skills
   update` refreshes it and `bay skills remove` deletes it. Only skills with a
   stub are installed; `workbay-admin` has none.
2. **The binary.** `bay skills get <name>` prints any bundled guide. The seeded
   `AGENTS.md` tells every agent to use this, so a bay works without a prior
   install and without the harness discovering `.agents`. `workbay` points an
   agent at `workbay-admin` with `bay skills get workbay-admin`.

`install` and `update` replace a regular skill file atomically with a temporary
file and a rename. A symlinked `SKILL.md` that resolves to a regular file is
written through the link, so a store managed by a dotfile tool keeps its link;
a link that resolves to nothing, or to something that is not a regular file, is
unlinked and replaced by a regular file. A store may instead link the whole
skill directory, which is what a tool like `stow` leaves; `install` then writes
into the linked directory. `remove` does not delete through the two links bay
handles: it unlinks a symlinked `SKILL.md`, and it unlinks a symlinked skill
directory rather than the file inside its target, so the dotfile-managed copy
survives. A link above the skill's own directory, such as one at
`<store>/skills`, is followed, the way `rm` would follow it. After unlinking a
file it deletes the skill's own directory when that is left empty, and it never
removes `<store>/skills`.

A bay does not carry its own copy of any skill. A copy per bay would go stale
as soon as a skill changes, and would give the same question two answers. The
binary is the source of truth; an installed stub is a pointer that records a
revision.

## The state of an installed stub

One inspection decides the state of one bundled stub in a store, and both
`bay skills status` and the warning `bay create` prints render from its result,
so the two cannot disagree. Per stubbed skill:

| State | Meaning |
|---|---|
| `not_installed` | Nothing is at `<store>/skills/<name>/SKILL.md` |
| `current` | The installed file is byte-identical to the bundled stub |
| `older` | The installed stub records a lower revision |
| `newer` | The installed stub records a higher revision |
| `unexpected` | No readable frontmatter, a file bay cannot read, another skill's name, no integer revision, the bundled revision with different text, or a link whose target is missing |

`workbay-admin` has no stub, so it has no store state and is skipped by
`status`, `install`, `update`, `remove`, and the `bay create` check.

The last case matters because one revision means one text. An equal revision
with different bytes means the file was edited outside `bay`. Anything `bay`
cannot recognise means the store was changed in a way bay did not anticipate,
and the user has to intervene. A file bay cannot read is one of those states
rather than an error, so `status` reports it and `install --force` can replace
it. `bay skills install --force` replaces such a file and
`bay skills remove --force` deletes it; `bay skills update` refuses it. Both
handle an empty directory where the file belongs and a link that does not
resolve to a regular file. The one case both refuse is a directory that holds
anything, because the `bay skills` commands never delete a directory
recursively; the user clears it and runs the command again.

## Commands

| Command | Purpose |
|---|---|
| `bay skills list [--json]` | The catalog: every skill `bay skills get` can print, with its description |
| `bay skills status [--dir DIR] [--json]` | The state of each bundled stub in the store |
| `bay skills get <name> [--json]` | Print the guide |
| `bay skills install [--dir DIR] [--force] [--json]` | Write every bundled stub into a skill store |
| `bay skills update [--dir DIR] [--force] [--json]` | Refresh installed stubs |
| `bay skills remove [--dir DIR] [--force] [--json]` | Remove installed stubs |

`list` reads no store: it is the catalog of guides, not a report on an
installation, so it takes no `--dir`. `list` and `get` cover all three guides,
including `workbay-admin`; the other subcommands work through the bundled stubs
and cover only `workbay` and `working-in-a-bay`.

`--dir` is the root of the skill store, not the `skills` directory inside it. A
value must be absolute or start with `~`; a relative path is rejected because a
subcommand runs with its working directory in a bay that may later be archived.
`~` expands against `HOME`.

`install` writes a stub only when it is absent or already current. Without
`--force` it refuses anything else, and the refusal names the command the state
calls for: `bay skills update` for an older stub, and `--force` for a newer
stub or a file it cannot account for. With `--force` it replaces a file, an
empty directory where the file belongs, a link that does not resolve to a
regular file, or anything else occupying the skill's own directory. A directory
holding anything is refused.

`update` writes an older stub, writes nothing for a current one, and reports a
missing one as not installed without changing anything. It refuses a newer stub
without `--force`, because a newer stub was written by a newer `bay`. It refuses
an unexpected file without `--force` as well.

`remove` reports a missing stub as a success that says it is not installed, so
cleanup can be scripted. It deletes a current or older stub, and it deletes a
directory where the stub belongs when that directory is empty. It also deletes a
file that occupies the skill's own directory, since no stub can be there. It
refuses a newer stub or an unexpected file without `--force`; `--force` behaves
as it does for `update`, and deletes the file rather than replacing it. A
directory holding anything is refused, as it is by `install`. The record and the
human line name the path that was removed, which is the store's skill directory
when that directory was the link.

`install`, `update` and `remove` work through the bundled stubs in bundle order
and stop at the first failure. A refusal for one skill leaves the skills after it
untouched, and a stub written before the failure stays written, so a partial run
is visible only from the error: nothing is printed for the skills that were
reached. `--force` applies to every skill.

The output is one block per skill for `list` and `status`, with two-space
indented detail below the name, and one line per skill for `install`, `update`
and `remove`. `--json` reports an array of records in every case. `get` prints
the guide without decoration so it can be redirected or read directly, and
`get --json` carries the same guide in `content`. `list --json` reports `name`
and `description`. `status --json` reports `name`, `path`, `state`,
`installed_revision`, `bundled_revision`, and `reason`, which explains an
`unexpected` state and is null otherwise. Neither `list` nor `get` reports a
skill version, because there is none.

## Staleness

An installed stub records a revision, not the guidance, so it cannot go stale in
content. `bay create` checks every bundled stub in the default store
(`~/.agents`) after creating a bay, and warns once for each skill whose stub is
not current. The check is what the `check_installed_skills` setting governs, and
turning it off is the only thing that setting does. Per state:

- Not installed: no warning. The bay's `AGENTS.md` still loads the guide with
  `bay skills get`, so nothing is broken.
- Current: no warning.
- Older: a warning on stderr names both revisions and the running `bay` version,
  and asks for `bay skills update`.
- Newer: a warning names both revisions, says the stub was installed by a newer
  version of `bay`, and asks for `bay skills update --force` to downgrade it.
- Unexpected: a warning says the installed file is unrecognised, names it and
  says why, and asks for `bay skills install --force`, because `bay skills
  update` refuses it.

The warnings go to stderr, so `bay create --json` still writes only JSON to
stdout. They are warnings rather than prompts because `bay create` is expected
to run from a coordinator or another command with no terminal to answer a prompt.

`check_installed_skills` defaults to `true` and turns the automatic check off.
It governs that check alone: `bay skills status` is an explicit question about
the store, so it reports the same states whether the setting is on or off, and
so do `install`, `update`, `remove`, `get`, and `list`. A create that runs with
the check off reads neither the store nor the stubs in it, so it neither warns
nor reports anything about them.

Because `bay skills update` stops at the first refusal, a newer or unrecognised
stub blocks the skills after it. `bay skills install --force` writes every
bundled stub it can replace, so it clears that block in one run, with the one
exception above: a directory holding other files has to be cleared by hand
first. The `bay create` warning names that fallback.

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
- Giving `workbay-admin` a stub if agents need to enter through it directly
  instead of reaching it from `workbay`.
