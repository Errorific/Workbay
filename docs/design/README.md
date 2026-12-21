# Design

Product designs and specifications for Workbay.

Design documents are living specifications for how Workbay works. They
describe *what* something looks like in practice. For the *why* behind choices,
see and cross-reference the related
[architectural decision records](../decisions/). Identify deferred or undecided
aspects explicitly rather than leaving silent gaps.

Add every design document to this index in the same change that creates it.

## Index

| Document | Description |
|---|---|
| [Agent guidance](agent-guidance.md) | The `AGENTS.md` seeded into a bay and the skills bundled with `bay`, including installation, updates, and version checks |
| [Bays](bays.md) | Where bays live, the manifest that identifies one, how a command targets a bay, and how `bay create`, `bay add`, `bay projects`, `bay libraries update`, `bay list`, `bay cd`, `bay status`, `bay close`, `bay restore` and `bay prune` work |
| [Configuration](configuration.md) | Where the user configuration lives, its format, and how it is loaded |
| [Shell integration](shell-integration.md) | What `bay shell init` prints, the wrapper that lets a command change directory, the directive a command uses to ask for it, and the values completion offers |
