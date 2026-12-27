# Architectural Decision Records

This directory contains Architectural Decision Records (ADRs) for Workbay.
ADRs capture significant decisions along with the context and reasoning behind
them.

## Rules

- **Substantively immutable after merge.** An ADR may be revised while its
  branch is under review. Once merged into the default branch, only
  non-substantive formatting and organizational metadata may change. Changes to
  its recorded context, options, rationale, decision, or consequences require a
  new ADR that supersedes or narrows it.
- **Narrowing is partial supersession.** When a new decision replaces part of a
  merged ADR and leaves the rest in force, do not mark the old ADR `superseded`:
  that retires reasoning which still governs. Add the new ADR to the old one's
  `references`, leave `superseded_by` null, and give the index row a status such
  as `Accepted, narrowed by`, so a reader of the old record is sent to what
  changed.
- **Date-prefixed.** Name files as `YYYY-MM-DD-short-description.md`.
- **Cross-referenced.** Related ADRs link through frontmatter. Keep
  organizational metadata current when ADRs are related, accepted, or
  superseded without changing the substantive record.

## Format

Use this template for a new ADR. Keep the tone analytical and direct, state
trade-offs plainly, and make the decision brief and definitive. Use an H3
subsection with explicit pros and cons for each option considered. The
`references` field is an array of relative paths to related ADRs, research,
design documents, or development guides.

```markdown
---
title: Short descriptive title
date: YYYY-MM-DD
status: proposed | accepted | superseded
references: []
superseded_by: null
---

# Title

## Context

What is the situation that calls for a decision? What forces are at play?

## Options Considered

### Option

- Pros
- Cons

## Decision

What was decided and why.

## Consequences

What follows from this decision -- both positive and negative.
```

## Maintenance

Add every ADR to this index in the same change that creates it. Cross-reference
related research, design documents, and decisions. When a new ADR supersedes a
merged ADR, update its organizational metadata without changing the substantive
record.

## Index

| Date | Decision | Status |
|---|---|---|
| 2026-11-02 | [Implement bay in Rust](2026-11-02-implement-bay-in-rust.md) | Accepted |
| 2026-11-13 | [Store user configuration in an XDG TOML file](2026-11-13-store-user-configuration-in-xdg-toml.md) | Accepted |
| 2026-11-16 | [Locate bays by a manifest inside each bay](2026-11-16-locate-bays-by-a-manifest-in-each-bay.md) | Accepted, narrowed by [Name bays by their directory](2026-11-18-name-bays-by-their-directory.md), [Record bay purpose as a summary and description](2026-12-26-record-bay-purpose-as-summary-and-description.md) and [Serialize manifest writes with a sidecar lock](2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md) |
| 2026-11-17 | [Archive bays inside the workbays root](2026-11-17-archive-bays-inside-the-workbays-root.md) | Accepted, narrowed by [Name bays by their directory](2026-11-18-name-bays-by-their-directory.md), [Restore an archived bay](2026-11-30-restore-an-archived-bay.md) and [Prune archived bays by the manifest archive date](2026-12-20-prune-archived-bays-by-the-manifest-archive-date.md) |
| 2026-11-18 | [Name bays by their directory](2026-11-18-name-bays-by-their-directory.md) | Accepted, narrowed by [Record bay purpose as a summary and description](2026-12-26-record-bay-purpose-as-summary-and-description.md) |
| 2026-11-25 | [Add projects by name from project libraries](2026-11-25-add-projects-by-name-from-project-libraries.md) | Accepted, narrowed by [Treat a branch as stored when a remote holds its commits or its content](2026-11-30-treat-a-branch-as-stored.md) and [Copy added projects from the remote default branch](2026-12-21-copy-added-projects-from-the-remote-default-branch.md) |
| 2026-11-30 | [Restore an archived bay by its archive name](2026-11-30-restore-an-archived-bay.md) | Accepted |
| 2026-11-30 | [Treat a branch as stored when a remote holds its commits or its content](2026-11-30-treat-a-branch-as-stored.md) | Accepted |
| 2026-11-30 | [Ship agent guidance with the binary](2026-11-30-ship-agent-guidance-with-the-binary.md) | Accepted, narrowed by [Separate the tool reference from bay conduct](2026-12-02-separate-the-tool-reference-from-bay-conduct.md) and [Install a stub that points at the bundled guide](2026-12-14-install-a-stub-that-points-at-the-bundled-guide.md) |
| 2026-12-02 | [Separate the tool reference from bay conduct](2026-12-02-separate-the-tool-reference-from-bay-conduct.md) | Accepted, narrowed by [Install a stub that points at the bundled guide](2026-12-14-install-a-stub-that-points-at-the-bundled-guide.md) and [Split setup and maintenance guidance into a guide-only skill](2026-12-20-split-setup-and-maintenance-guidance-into-a-guide-only-skill.md) |
| 2026-12-02 | [Publish release binaries on GitHub](2026-12-02-publish-release-binaries-on-github.md) | Accepted, extended by [Add a Homebrew tap](2026-12-04-add-a-homebrew-tap.md) |
| 2026-12-04 | [Add a Homebrew tap](2026-12-04-add-a-homebrew-tap.md) | Accepted |
| 2026-12-09 | [Install shell integration as a wrapper with dynamic completions](2026-12-09-install-shell-integration-as-a-wrapper.md) | Accepted |
| 2026-12-14 | [Install a stub that points at the bundled guide](2026-12-14-install-a-stub-that-points-at-the-bundled-guide.md) | Accepted, narrowed by [Split setup and maintenance guidance into a guide-only skill](2026-12-20-split-setup-and-maintenance-guidance-into-a-guide-only-skill.md) |
| 2026-12-15 | [Generate bay names from random words](2026-12-15-generate-bay-names-from-random-words.md) | Accepted |
| 2026-12-20 | [Split setup and maintenance guidance into a guide-only skill](2026-12-20-split-setup-and-maintenance-guidance-into-a-guide-only-skill.md) | Accepted |
| 2026-12-20 | [Prune archived bays by the manifest archive date](2026-12-20-prune-archived-bays-by-the-manifest-archive-date.md) | Accepted |
| 2026-12-21 | [Copy added projects from the remote default branch](2026-12-21-copy-added-projects-from-the-remote-default-branch.md) | Accepted |
| 2026-12-21 | [Update project libraries from their remotes](2026-12-21-update-project-libraries-from-their-remotes.md) | Accepted, narrowed by [Update project libraries in parallel with a failure threshold](2026-12-27-update-project-libraries-in-parallel-with-a-failure-threshold.md) |
| 2026-12-26 | [Target a defaulted bay with an option](2026-12-26-target-a-defaulted-bay-with-an-option.md) | Accepted |
| 2026-12-26 | [Record bay purpose as a summary and description](2026-12-26-record-bay-purpose-as-summary-and-description.md) | Accepted |
| 2026-12-26 | [Serialize manifest writes with a sidecar lock](2026-12-26-serialize-manifest-writes-with-a-sidecar-lock.md) | Accepted |
| 2026-12-27 | [Update project libraries in parallel with a failure threshold](2026-12-27-update-project-libraries-in-parallel-with-a-failure-threshold.md) | Accepted |
| 2026-12-28 | [Update user configuration from the current template](2026-12-28-update-user-configuration-from-the-template.md) | Accepted |
