---
title: Target a defaulted bay with an option
date: 2026-12-26
status: accepted
references:
  - ../design/bays.md
  - ../design/shell-integration.md
  - 2026-11-18-name-bays-by-their-directory.md
superseded_by: null
---

# Target a defaulted bay with an option

## Context

`bay add`, `bay status`, and `bay close` act on one existing bay. They accepted
an optional positional slug, and without one they targeted the bay holding the
working directory. In practice the working directory is usually the target, and
the positional slug was an override rather than the command's subject.

Two shapes made that unclear. `bay add <target> [slug]` put the bay after an
arbitrary repository URL or project name, where it was easy to miss and hard to
describe as an override. `bay status [slug]` looked the same whether the slug
was required or defaulted. The commands that genuinely name something
positionally are different in kind: `bay cd <slug>` requires a bay,
`bay restore <name>` requires an archive entry's name, and `bay create [slug]`
names a new bay or generates one.

## Options Considered

### Keep the optional positional slug

- Pros: shortest to type, and it is the shape those three commands already had.
- Cons: the optional override looks like the command's subject, and in `bay add`
  two adjacent positionals have unrelated meanings. Help text and completion
  cannot present the bay as an override.

### Take `--bay <slug>` where the bay defaults, keep required names positional

- Pros: `--bay` reads as choosing another bay than the one the working
  directory already implies. It is unambiguous beside `bay add`'s target and
  the commands' flags, and completion attaches to the option's value.
  `bay cd <slug>`, `bay create [slug]`, and `bay restore <name>` keep direct
  positional names because each is the command's subject and has no implicit
  default.
- Cons: more typing for the override, and it breaks callers that pass the
  optional slug positionally.

### Use `--bay <slug>` on every command that names a bay

- Pros: one syntactic rule for bay names across the CLI.
- Cons: `bay cd --bay <slug>` and `bay create --bay <slug>` are awkward because
  neither overrides a working-directory target; `bay create` names a new bay
  and `bay restore` takes an archive entry name that is not reliably a slug. A
  global flag would also appear on commands that take no bay at all.

## Decision

`bay add`, `bay status`, and `bay close` take the bay as an optional
`--bay <slug>` option, defaulting to the bay holding the working directory.
They no longer accept a positional bay slug. `bay cd <slug>` keeps its required
positional slug, and `bay create [slug]` and `bay restore <name>` keep their
positional arguments. `--bay` is not a global flag.

## Consequences

- The change is a breaking CLI change for the three commands, accepted while
  Workbay is pre-release and recorded in the changelog.
- Help text, shell completion, tests, the README, and the bundled `workbay`
  guide present the bay as an option; the completion candidate function moves
  to the option's value.
- `--json` output, the manifest, and the commands' behavior when `--bay` is
  omitted are unchanged.
- Commands added later that override the working-directory bay should use the
  same `--bay <slug>` option.
