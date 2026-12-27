---
title: Update project libraries in parallel with a failure threshold
date: 2026-12-27
status: accepted
references:
  - 2026-12-21-update-project-libraries-from-their-remotes.md
  - ../design/bays.md
  - ../design/configuration.md
superseded_by: null
---

# Update project libraries in parallel with a failure threshold

## Context

[Update project libraries from their remotes](2026-12-21-update-project-libraries-from-their-remotes.md)
decided how `bay libraries update` safely fetches each project and
fast-forwards its local default branch without disturbing local work. It also
recorded a sequential run that reported every project and let one failure pass
through to the rest of the run. A library can hold many independent checkouts,
so updating them one at a time spends most of the run waiting on git and the
network, while a persistent failure can keep the run busy on every remaining
project.

Parallel updates must not run concurrent git commands in one checkout. A
library can be configured directly and through a symlink alias, so two
configured paths can name the same physical directory and list the same
checkouts twice. The command also needs a bounded failure policy that does not
discard results from work already in flight, without changing the per-project
safety rules or the deterministic `--json` contract.

## Options Considered

### Keep updates sequential and report every failure

- Pros
  - No worker coordination, no concurrent access to one checkout, and a stable
    line order for people and tools.
  - A failing project never prevents another project from being attempted.
- Cons
  - Large libraries run one project at a time and pay the full latency of
    every fetch.
  - A broken remote or local configuration can fail every remaining project
    instead of stopping at a useful threshold.

### Run unbounded parallel updates

- Pros
  - Maximum concurrency with no queue or thread limit to configure.
  - Simple scheduling: start every discovered project at once.
- Cons
  - Spawns one git process per project, which can overwhelm a machine or a
    remote service on a large library.
  - Still needs checkout deduplication and a failure policy, so it saves little
    implementation work.
  - Different thread counts change how much work is already in flight, making
    the failure behavior hard to reason about.

### Use a bounded worker pool with a configurable failure threshold

- Pros
  - Limits concurrent git processes to a configured number of threads.
  - Keeps project safety decisions and the discovery order unchanged while
    allowing independent checkouts to update at the same time.
  - A failure threshold stops fresh work while letting in-flight work report
    its result, and a per-run flag can disable the abort.
  - Canonical library deduplication prevents concurrent git commands in one
    physical checkout even when a library is configured through a symlink.
- Cons
  - Adds worker coordination, two configuration settings, and two CLI flags.
  - Human output order becomes completion order, while JSON must collect by
    discovery index to stay deterministic.
  - In-flight work can push the touched failure count above the threshold that
    triggered the abort, so the threshold and actual failed count must be
    reported distinctly.

## Decision

`bay libraries update` discovers projects sequentially as before and
deduplicates configured library directories by canonical filesystem identity.
A library configured more than once, including directly and through a symlink
alias, is read once at its first configured path, preserving discovery order
and leaving one reported result per touched checkout.

Updates run on a bounded worker pool of at most `library_update_threads`
threads, defaulting to 5, and each distinct checkout is touched once.
`--threads <N>` overrides the setting for one run and must be a positive
integer. The main thread writes one human line per touched project as each
project finishes and then writes the summary, preserving broken-pipe behavior.
`--json` collects touched `projects` by discovery index so output stays
deterministic in name and library order.

`library_update_failure_threshold` defaults to 4 and must be a positive
integer. A run counts cumulative touched projects whose status is `failed`;
`updated`, `up_to_date`, `fetched`, and `skipped` results do not count. When
the count reaches the threshold, update stops scheduling fresh projects, lets
in-flight workers finish and report, omits untouched projects from `projects`,
and counts them in `not_attempted`. The same threshold behavior applies
regardless of thread count. `--continue-on-failure` disables the abort for one
run, attempts every project, and keeps the existing failure exit behavior.

An aborted run exits nonzero and prints
`bay: update aborted after <threshold> failures; <not_attempted> projects not attempted`
to stderr, naming the configured threshold that triggered the abort rather than
any extra in-flight failures. The human summary and JSON `failed_count` and
`failed_projects` still report the actual touched failures. Every update report
carries `failed_count`, `failed_projects` with `name`, `path`, and `reason` when
present, `aborted`, and `not_attempted` alongside `projects`.

Both settings are reported by `bay config show`, documented in the seeded
configuration file, and reject zero with an error naming the setting; negative
or non-integer values are TOML parse failures. The per-project fetch and
fast-forward rules from
[Update project libraries from their remotes](2026-12-21-update-project-libraries-from-their-remotes.md)
remain in force.

## Consequences

This narrows
[Update project libraries from their remotes](2026-12-21-update-project-libraries-from-their-remotes.md):
reporting every project and continuing past any single failure now apply only
until the failure threshold is reached, or for a run given
`--continue-on-failure`. Its per-project fetch and fast-forward decision is
unchanged.

- Independent checkouts update concurrently within the configured bound, while
  aliased library paths cannot schedule concurrent git commands in one physical
  checkout. `bay projects` shares the same canonical deduplication, so an
  aliased library also lists its projects once at the first configured path.
- Human output remains one line per touched project in completion order, and
  JSON remains deterministic in discovery order.
- In-flight workers may finish with failures after the threshold is reached.
  The human summary and JSON keep that actual failed count, while stderr names
  the threshold that stopped scheduling and the number of unattempted projects.
- A run can abort with `not_attempted` equal to zero when every discovered
  project had already started before the threshold was reached.
