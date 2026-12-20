---
title: Separate the tool reference from bay conduct
date: 2026-12-02
status: accepted
references:
  - 2026-11-30-ship-agent-guidance-with-the-binary.md
  - ../design/agent-guidance.md
  - 2026-12-14-install-a-stub-that-points-at-the-bundled-guide.md
  - 2026-12-20-split-setup-and-maintenance-guidance-into-a-guide-only-skill.md
superseded_by: null
---

# Separate the tool reference from bay conduct

## Context

`bay` shipped one skill, `workbay`, scoped to working inside a bay. It covered
orienting in a bay, deciding which projects the task needs, adding them, working,
and handing off, and it ended with "do not run `bay close`". Nothing described
creating, listing, closing, restoring, or configuring a bay, and the seeded
`AGENTS.md` referred to "the coordinator" without defining it.

Adding that material raised a choice about how to divide the guidance, and the
two halves are not the same kind of thing. The commands are one subject: an agent
working inside a bay runs `bay add` and `bay status` there, and whoever owns the
bay's lifecycle runs `bay create` and `bay close`. Conduct is another: what an
agent may do to the bay it is working in, and what it leaves to that owner.

## Options Considered

### One skill covering the tool and the conduct

- Pros: one file, one version, one install, and no duplication of targeting or
  the `bay status` findings.
- Cons: a tool reference has to describe every command, so the conduct rules
  would sit inside a manual consulted for syntax, and the one caller that must
  not run `bay close` would read the `--force` recipe there.

### Two skills split by audience

- Pros: each description matches an audience.
- Cons: audience is the wrong axis. The agent working inside a bay is also a user
  of the tool, so a reference written for "whoever manages bays" either excludes
  it or claims an audience it does not have. Both skills would also overlap on
  the commands each caller runs.

### Two skills split by tool and conduct

- Pros: the tool reference stays complete for every caller; the conduct rules
  stay a short document that assumes the reference; each description matches one
  question, whether a command is involved or whether the task is being done
  inside a bay.
- Cons: two files, two versions, and the `bay status` findings appear in both,
  because the agent inside the bay needs them and the reference has to describe
  the command.

## Decision

Bundle two skills:

- `workbay` is the reference for the tool. It documents every command, its
  flags, what it changes, and the rules that keep work safe, for any caller.
- `working-in-a-bay` is the conduct skill for a task done inside a bay. It covers
  which projects the task needs, adding them, working, and handing off, and it
  defers command mechanics to `bay skills get workbay` rather than repeating
  them.

`working-in-a-bay` stacks on `workbay`. The reference applies to every
invocation, including the ones the agent inside a bay makes; the conduct skill
narrows what that agent does to the bay it is in. Neither skill is a role, and
the reference is not withheld from the agent whose conduct the other skill
constrains.

## Consequences

- An agent working inside a bay is told by `AGENTS.md` and by the conduct skill
  what not to do to that bay, while the reference still answers its `bay status`
  and `bay add` questions.
- The tool reference carries one line pointing at the conduct skill, and the
  conduct skill points at the reference for mechanics.
- `bay create` warns once per installed skill that differs, rather than once in
  total.
- Each skill's version moves independently, so a change to the conduct skill
  does not require reinstalling the reference.
- The `bay status` findings and the targeting rules are documented in both
  skills. Keeping each useful on its own is worth that duplication, because a
  bay can load one without the other.
- Adding a skill remains a Markdown file and a line in the bundle.
