# Documentation

Detailed documentation for Workbay. For a project overview, see the
[top-level README](../README.md).

## Structure

| Directory | Purpose | Mutability |
|---|---|---|
| [user/](user/) | Extended user documentation | Evergreen |
| [development/](development/) | Development setup, testing, patterns, and style guides | Evergreen |
| [decisions/](decisions/) | Architectural decision records | Substantively immutable after merge |
| [research/](research/) | Investigations and analysis by topic | Evergreen |
| [design/](design/) | Product designs and specifications | Evergreen |

## Which Directory Do I Use?

**I'm documenting how to use Workbay.** Put it in `user/`. The root README is
a landing page; detailed usage, configuration reference, and examples go here.

**I'm documenting how to work on Workbay.** Put it in `development/`. Setup
instructions, testing scenarios, debugging guides, style guides, and development
patterns belong here.

**I've made or am proposing a significant decision.** Write an ADR in
`decisions/`. ADRs capture the context, options considered, and rationale behind
a choice. They may be revised during branch review. After merge, only
non-substantive formatting and organizational metadata may change; changes to
recorded context, options, rationale, decisions, or consequences require a new
ADR. See the [decisions README](decisions/README.md) for the format.

**I'm investigating something.** Put it in `research/`. Research documents are
arranged by topic and reflect the current understanding. When findings disprove
or change earlier conclusions, update the document. If a reversal is significant
enough to note, briefly explain it without preserving the full history of
superseded conclusions inline.

**I'm specifying how something should work.** Put it in `design/`. Design
documents are the living specifications for Workbay's product behavior. An
ADR records *why* a choice was made; a design document describes *what* that
choice looks like in practice. ADRs and design documents will often reference
each other.

## Maintenance

- Update the applicable subdirectory README whenever adding, renaming, moving,
  or removing a document. These indexes are the canonical inventory of detailed
  documentation.
- Keep evergreen documents current rather than preserving obsolete guidance.
- Use relative links for references between repository documents.
- Use `--` rather than Unicode em dashes.
- Add language identifiers to fenced code blocks and use pipe tables for
  tabular data.
- Prefer ASCII diagrams over external image files when they communicate the
  structure clearly.
- Use `##` for the main sections within an individual document.
