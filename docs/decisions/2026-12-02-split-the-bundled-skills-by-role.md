---
title: Split the bundled skills by role
date: 2026-12-02
status: accepted
references:
  - 2026-11-30-ship-agent-guidance-with-the-binary.md
  - ../design/agent-guidance.md
superseded_by: null
---

# Split the bundled skills by role

## Context

`bay` shipped one skill, `workbay`, scoped to working inside a bay. It covered
orienting in a bay, deciding which projects the task needs, adding them,
working, and handing off, and it ended with "do not run `bay close`". Nothing
described creating, listing, closing, restoring, or configuring a bay, which is
the half of the tool that decides whether a bay can be archived. The seeded
`AGENTS.md` already referred to "the coordinator" without defining it anywhere.

Adding that material raised a choice: one skill covering the whole tool, or two
skills split by role. The two roles have different permissions. Whoever manages
bays decides when a bay is archived and may force a close past a finding. The
agent working inside one must not close the bay it is working in, because work
that exists only there is what closing risks.

## Options Considered

### One skill covering the whole tool, with role-gated sections

- Pros: one file, one version, one install, and no duplication of the targeting
  and status rules.
- Cons: the in-bay agent's central rule is that it must not close the bay it is
  working in, and the same document would carry the `bay close --force` recipe
  for the role that decides it. The role fork at the top of the file is exactly
  the part an agent skims past. One description also has to match both
  situations, so it over-triggers for each.

### Two skills, split by role

- Pros: the artifact enforces the boundary instead of documenting it; each
  description matches one situation; the general skill can document every
  command honestly, since an agent that runs `bay --help` will find them anyway.
- Cons: two files, two versions, and shared material (targeting, `bay status`)
  written twice. `bay create` must check both installed copies.

## Decision

Bundle two skills, split by role:

- `workbay` covers the whole command surface for anyone managing bays: create,
  add, list, status, close, restore, config, and skill management, plus the rules
  that keep work safe. Its description steers to managing bays rather than to
  working inside one.
- `working-in-a-bay` keeps the in-bay playbook and does not repeat the command
  reference, deferring to `bay skills get workbay` for it.

The split is by role rather than by command list, because the permissions differ
rather than the subject matter. The general skill documents every command
deliberately: withholding the ones the in-bay role must not use would not stop an
agent from finding them with `bay --help`, and would make the skill a worse
reference for the role that does use them. The guardrail lives in the in-bay
skill and the seeded `AGENTS.md`, which are what an agent inside a bay loads.

## Consequences

- An agent inside a bay is told by `AGENTS.md` and by its skill not to create,
  close, restore, or configure the bay it is working in. The general skill says
  the same in one line, but the in-bay skill is the document that carries the
  rule.
- `bay create` warns once per installed skill that differs, rather than once in
  total.
- Each skill's version moves independently, so a change to the in-bay playbook
  does not require reinstalling the general skill.
- Targeting rules and `bay status` semantics are documented in both skills.
  Keeping each skill self-sufficient is worth that duplication, because a bay can
  load one without the other.
- Adding a skill remains a Markdown file and a line in the bundle.
