---
title: Split setup and maintenance guidance into a guide-only skill
date: 2026-12-20
status: accepted
references:
  - 2026-11-30-ship-agent-guidance-with-the-binary.md
  - 2026-12-02-separate-the-tool-reference-from-bay-conduct.md
  - 2026-12-14-install-a-stub-that-points-at-the-bundled-guide.md
  - ../design/agent-guidance.md
superseded_by: null
---

# Split setup and maintenance guidance into a guide-only skill

## Context

The `workbay` guide reached 20,473 bytes against the 20,480 byte cap imposed by
`bay skills get` printing a whole guide as one command's output. The cap is
sized to the tightest default command-output window of the supported harnesses,
so the guide cannot simply grow past it. `workbay` already describes the
commands used to operate a bay, and its largest sections include `bay skills`
(3,787 bytes) and `bay config` (2,161 bytes), followed by `bay shell init` and
`bay cd`. Those commands are setup and maintenance operations that an agent
working in a bay rarely runs.

The earlier design reserved splitting a guide for when the cap forced it, and
assumed a split guide would be its own skill with no stub. Now the cap is at
the limit, so the split has to happen.

## Options Considered

### Raise the guide size cap

- Pros: no change to the skill bundle, the command reference, or the agent
  workflow.
- Cons: the cap exists because a harness can truncate command output. Raising it
  risks an agent reading only part of the guidance, which is what the cap is
  meant to prevent.

### Split setup commands into a separate skill with its own stub

- Pros: installed skill stores would show the setup skill as a separate entry,
  so a harness could select it directly by its description.
- Cons: it creates a second entry point. An agent entering through
  `workbay-admin` would also need the basics of Workbay and bay operation, or
  the guide would have to repeat them. It adds a third stub to install, update,
  status, and `bay create` warnings for commands that are rarely used.

### Split setup commands into a guide-only skill reached from `workbay`

- Pros: `workbay` remains the single entry point. It keeps the complete command
  table and a short `bay skills get` section, so an agent can walk from the
  table to the guide that documents a command. The main guide gains space
  without changing what an install writes into a skill store or how staleness is
  checked.
- Cons: reading a setup command costs one extra tool call to print the guide,
  and the bundle has to distinguish a guide with a stub from a guide without
  one. `bay skills list` and `get` cover the new guide while `status`, `install`,
  `update`, `remove`, and `bay create` warnings cover only the stubbed skills.

## Decision

Move the `bay config`, `bay skills`, `bay shell init`, and `bay cd` reference
sections out of `assets/skills/workbay.md` into a new guide-only skill,
`workbay-admin`, at `assets/skills/workbay-admin.md`. It has no stub at
`skills/workbay-admin/SKILL.md`, so `bay skills install` continues to write
stubs only for `workbay` and `working-in-a-bay`. Its description lives in the
bundled skill list instead of in frontmatter, and `bay skills list` and `get`
include it.

`workbay` keeps its overview, the rules that keep work safe, the full command
table, and a short `bay skills get` section. The table names every command and
points the moved commands at `workbay-admin`; the get section tells an agent to
run `bay skills get workbay-admin` for the setup and maintenance reference.
`working-in-a-bay` and the seeded `AGENTS.md` point to the split too.

This narrows the tool-reference decision from
[Separate the tool reference from bay conduct](2026-12-02-separate-the-tool-reference-from-bay-conduct.md):
`workbay` is no longer a complete reference for every command by itself, but it
remains the entry point and the reference for operating a bay. The split is
progressive disclosure through the command table, not a hidden command surface.

## Consequences

- `workbay` drops below the cap with room for future changes, and
  `workbay-admin` fits comfortably below it as well.
- `bay skills list` reports three skills, while `bay skills install` writes two
  stubs and `bay skills status` reports only those two.
- An agent that runs `bay --help` still sees every command, and the command table
  says which guide documents the ones moved out of `workbay`.
- `workbay-admin` assumes `workbay` and `working-in-a-bay` for bay concepts and
  conduct; it is not designed to be loaded without them.
- The skill bundle has two kinds of entry: an installable skill with a stub and
  a guide, and a guide-only skill with a description and guide.
