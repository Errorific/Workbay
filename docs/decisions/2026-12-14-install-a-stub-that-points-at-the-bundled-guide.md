---
title: Install a stub that points at the bundled guide
date: 2026-12-14
status: accepted
references:
  - ../design/agent-guidance.md
  - ../research/agent-skill-distribution.md
  - 2026-11-30-ship-agent-guidance-with-the-binary.md
  - 2026-12-02-separate-the-tool-reference-from-bay-conduct.md
  - 2026-12-20-split-setup-and-maintenance-guidance-into-a-guide-only-skill.md
superseded_by: null
---

# Install a stub that points at the bundled guide

## Context

Each bundled skill carried its own date-based `metadata.version`, stamped by hand
by whichever change touched the skill. The date was a guess at the release that
would carry it, and a change that guessed wrong had no way to notice. Two
consequences followed. Changesets advanced the stamp into the future to avoid a
collision with the release that had not happened yet, and the bundled `workbay`
skill was stamped `2026.12.15` on 2026-12-14. The comparison that decides whether
an installed copy is stale was therefore built on a number nobody could keep
honest.

The version also papered over a second problem: the installed copy was the whole
skill text, so it could go stale in content, and the version existed to detect
that. Meanwhile `bay skills get` printed a copy that always matched the binary,
so the same question had two answers and one of them could rot.

## Options Considered

### Keep the independent date version

- Pros: no change to the install, the store layout, or the JSON contracts.
- Cons: the stamp stays a hand-maintained guess; changesets have to keep pushing
  dates into the future to stay ahead of releases; an installed copy still
  carries guidance that a later binary has replaced.

### Add a timestamp suffix between releases

- Pros: two changesets on one day can still be ordered without agreeing on a
  release date.
- Cons: it makes the guess more precise without making it correct, and the
  ordering still has nothing to do with the guidance being current. The
  comparison it feeds is the wrong comparison.

### Stamp the `bay` version at release

- Pros: no invented dates; the stamp comes from the build that produced it.
- Cons: every release moves the version, so a `bay` release that changes no
  guidance forces a reinstall, which is exactly what an independent version was
  introduced to avoid. It also couples the release pipeline to the skill files.

### Install a stub that points at the bundled guide

- Pros: the installed copy is a pointer, so it cannot go stale in content and the
  running binary is the only source of guidance. The number left in the file can
  then be a plain integer revision whose only job is ordering, which no changeset
  has to guess. `bay skills get` already prints the guide, and the `AGENTS.md`
  seeded into a bay already sends every agent there.
- Cons: a harness that reads only the installed copy sees a pointer rather than
  the guidance, so it depends on `bay skills get` working. It costs a command
  invocation to read the guide, and `bay skills remove` has to exist because the
  stub is disposable.

## Decision

`skills/<name>/SKILL.md` becomes a stub and `assets/skills/<name>.md` becomes the
guide. The stub records the skill's name, its description, and an integer
`metadata.version` revision, and its body tells an agent to run
`bay skills get <name>` and follow the guide it prints. The guide has no
frontmatter, so the description has one home.

The revision is a plain integer, bumped by one when the stub text changes and
left alone while a change is under review. Currentness is decided by comparing
bytes, not revisions: an installed file is current when it is byte-identical to
the bundled stub. The revision is used only to refuse replacing a stub written by
a newer `bay` with an older one, and to order that comparison.

Anything the running binary cannot account for is refused rather than guessed
at: no readable frontmatter, a file it cannot read, another skill's name, no
integer revision, the bundled revision with different text, or a link whose
target is missing. `bay skills update` refuses such a file, so the remedy is
explicit: `bay skills install --force` replaces it and `bay skills remove
--force` deletes it. `bay skills remove` exists so a store can be cleaned up
without leaving stale pointers behind.

## Consequences

- An installed copy cannot go stale in content. It names a guide and a revision,
  and the guide always comes from the binary that prints it.
- Currentness is byte comparison, so a hand-edited stub is visible rather than
  being ordered as an older or newer version.
- `bay skills remove` is a first-class command, because stubs are disposable and
  a store should be cleanable without a manual `rm`. It unlinks a symlinked
  `SKILL.md` or skill directory rather than deleting what the link names.
- The automatic check `bay create` runs can be turned off with a configuration
  setting, which is implemented in a follow-up change rather than here.
- The repository `skills/` directory is no longer the full catalog for `gh skill`
  and `npx skills`. Those installers can still read the stubs, but the guidance
  they leave in place is the pointer rather than the text.
- The revision bump is review discipline, not a mechanism. Nothing detects a
  change to the stub text that forgot to bump it.
- Guides are printed as one command's output, so each is capped at 20 KiB to fit
  inside the tightest default output window of the harnesses this project
  supports. A guide that outgrows the cap becomes more than one skill.
