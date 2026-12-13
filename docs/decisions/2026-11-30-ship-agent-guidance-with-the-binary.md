---
title: Ship agent guidance with the binary
date: 2026-11-30
status: accepted
references:
  - ../design/agent-guidance.md
  - ../research/agent-skill-distribution.md
  - 2026-12-02-separate-the-tool-reference-from-bay-conduct.md
  - 2026-12-14-install-a-stub-that-points-at-the-bundled-guide.md
superseded_by: null
---

# Ship agent guidance with the binary

## Context

An agent starting in a bay needs to know that the directory is a workbay, where
it is safe to write, and how to decide which projects to add. Agent harnesses now
read `AGENTS.md` and the Agent Skills format, but they disagree about where
skills are discovered. A separate distribution channel would add a dependency and
could drift from the `bay` binary that owns the mechanics.

Before this change, `bay create` wrote nothing but the manifest. The task is to
ship instructions and a skill without making a bay depend on a network, a Node
runtime, or a particular harness.

## Options Considered

### Repository skills only, installed with `gh skill` or `npx skills`

- Pros: No code in `bay`; the ecosystem installers already support many agents.
- Cons: Requires a second tool and network access; does not guarantee the skill
  is present when a bay starts; the installed copy can drift from the binary.

### Per-agent installation from the binary

- Pros: Detects each harness and writes to the location it reads.
- Cons: Owning every harness's directory layout and legacy paths is maintenance
  that a one-skill tool does not need.

### Bundle the skill and seed `AGENTS.md`

- Pros: One source of truth in the binary; no network or extra tool; a bay works
  as soon as it is created; `bay skills get` always matches the binary.
- Cons: Installed copies need an explicit update; `.agents` is not read by every
  harness, so the seeded `AGENTS.md` must point at `bay skills get`.

### A Claude Code plugin or marketplace

- Pros: A single install for users of that harness.
- Cons: Bundles skills, agents, hooks and MCP servers, which is more machinery
  than one skill and an instruction file need; ties distribution to one
  harness.

## Decision

Ship the `workbay` skill in the repository at `skills/workbay/SKILL.md`, embed
it into the binary, and expose it through `bay skills list|get|install|update`.
`bay create` writes a built-in `AGENTS.md` into each new bay, and the skill is
installed into the user's skill store on request, defaulting to `~/.agents`.

The skill records its own version, which changes only when the skill changes.
`bay create` warns when an installed copy is older, newer, or otherwise
different from the bundled copy. `bay skills update` refreshes an older copy and
refuses to downgrade a newer one unless `--force` is passed. The warning is on
stderr rather than an interactive prompt, because bay creation is expected to run
without a terminal.

Keeping the skill at the repository's `skills/` path also makes it installable
by `gh skill install Errorific/Workbay` and `npx skills add Errorific/Workbay`.
Those are secondary routes, not requirements.

## Consequences

- A bay's instructions are seeded by the binary that created it, and `bay
  skills get` always prints the copy for the running binary.
- An installed skill is a cache. It goes stale after the skill changes until
  `bay skills update` runs, and the version in its frontmatter makes that
  visible. A `bay` release that does not change the skill does not require an
  update.
- An installed skill newer than the bundled one means a newer `bay` wrote it;
  `bay skills update` refuses to downgrade it without `--force`.
- Adding a skill means adding a Markdown file and a line in the bundle, until a
  skill needs multiple files.
- The `AGENTS.md` text is one embedded asset, ready to be replaced by a
  configuration setting.
- `bay status`'s future scan must treat `AGENTS.md` as bay furniture, not as
  stray work to report.
