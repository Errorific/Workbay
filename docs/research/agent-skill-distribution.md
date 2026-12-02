# Distributing agent skills from a CLI

This document records how command line tools ship agent skills, checked on
2026-11-30. It informs
[Ship agent guidance with the binary](../decisions/2026-11-30-ship-agent-guidance-with-the-binary.md)
and [Agent guidance](../design/agent-guidance.md).

Sources checked on that date: the Agent Skills specification at agentskills.io;
`gcx` v1.9.1 documentation; Todoist CLI 7.6.0's repository and README; the GitHub
CLI `gh skill` manual; the `npx skills` documentation and repository; pi's skills
documentation; Claude Code's memory and `.claude` documentation; and the skill
discovery notes collected at harnessnotes.com. Directory locations are the ones
those sources documented and can change between releases.

## What the format fixes

A skill is a directory with a `SKILL.md` containing YAML frontmatter and
Markdown instructions. The required fields are `name` and `description`, and the
body is loaded only when the skill is used. The specification deliberately leaves
discovery open: it defines the format, not where skills live or how an agent
finds them.

Two consequences matter for Workbay:

- `.agents` is the closest thing to a cross-harness location, but it is not
  universal. `AGENTS.md` is the reliable pointer when a harness does not read it.
- A skill placed at a bay root is not necessarily discovered from inside a
  project checkout, because some harnesses stop walking at the git root. An
  `AGENTS.md` in the bay root is loaded by harnesses that walk parent
  directories for context, but some stop that walk at the project root, so an
  agent that starts inside a project checkout may not see it. The design assumes
  the agent starts at the bay root and reads the skill before entering a
  project.

## Where harnesses look

| Harness | Project-level | User-level | Notes |
|---|---|---|---|
| pi | `.agents/skills/`, `.pi/skills/` | `~/.agents/skills/`, `~/.pi/agent/skills/` | Project scan stops at the git root; project trust is required; does not read `.claude/skills` |
| Claude Code | `.claude/skills/` up to the repo root | `~/.claude/skills/` | Does not document `.agents/skills`; reads `AGENTS.md` when no `CLAUDE.md` exists |
| Codex | `.agents/skills/` up to the repo root | `~/.agents/skills/`, `~/.codex/skills/` | Reads `AGENTS.md` |
| Cursor | `.agents/skills/`, `.cursor/skills/` | `~/.agents/skills/`, `~/.cursor/skills/` | Also reads several other harness folders for compatibility |
| OpenCode | `.agents/skills/`, `.claude/skills/`, `.opencode/skills/` | `~/.agents/skills/`, `~/.claude/skills/` | Project walk behavior has changed between versions |

## How tools ship skills

| Tool | Source | Install | Update | Print |
|---|---|---|---|---|
| gcx | Embedded bundle | `gcx agent skills install [--all] [--dir ~/.agents]` | `gcx agent skills update` | `gcx agent skills get <skill> [reference]` |
| Todoist CLI (`td`) | Embedded content plus a repository copy | `td skill install <agent>` into per-agent global directories | Automatic refresh after an upgrade, using a version stamp | Not offered |
| AWS CLI | Remote catalog | `aws agent-toolkit add-skill --skill-name ... [--agent ...]` | `update-skill` | `get-skill-file` |
| `gh skill` | A GitHub repository's `skills/*/SKILL.md` | `gh skill install <owner/repo> <skill> [--agent ...] [--scope ...]` | Source metadata supports `gh skill update` | Lists skills when no name is given |
| `npx skills` | A repository or discovery index | `npx skills add <owner/repo>` | Managed by the CLI | Discovery and install only |
| Claude Code plugin | A plugin marketplace | `/plugin install` | Plugin update | Plugin contents |

## Findings

- CLI-owned skills are usually embedded in the binary. `gcx` and `td` both do
  this, and both offer a way to inspect the bundled content.
- Installing into one cross-harness location with a `--dir` override is much
  less work than owning an agent table. Todoist maintains per-agent directories
  and a legacy path for Gemini; gcx keeps `--dir`.
- A repository `skills/` directory is worth keeping even when the binary embeds
  the content. `gh skill` and `npx skills` discover it without any code, so the
  same source supports users who prefer those tools.
- User-level installation has a staleness problem. Todoist refreshes installed
  copies after an upgrade; gcx exposes an explicit `update`. Recording the
  version in the skill makes the problem visible either way.
- Per-bay copies are the only way to guarantee a skill is present at session
  start with no install step, but they drift as the binary changes and give the
  same question more than one answer. An `AGENTS.md` pointer to a print command
  covers the same need without the copies.

## Implications for Workbay

Workbay follows the embedded bundle model: each skill lives in `skills/`, is
compiled into `bay`, and is installed into `~/.agents` on request. The seeded
`AGENTS.md` points every agent at `bay skills get working-in-a-bay` for the
in-bay playbook and `bay skills get workbay` for the command reference, so a bay
works without a prior install. Each skill records its own version, independent
of the package version, so a point release that does not change a skill does not
force an update; `bay create` warns once for each installed copy that differs.

The multi-agent directory layout is left as a follow-up. `--dir` already covers
the common cases, and the `AGENTS.md` pointer covers harnesses that do not read
`.agents`.
