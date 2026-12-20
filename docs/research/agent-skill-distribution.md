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

## The stub pattern, checked on 2026-12-14

`rex` installs a stub rather than its guidance. The installed copy at
`~/.agents/skills/rex/SKILL.md` is:

```yaml
---
name: rex
description: Use the rex CLI to manage Rex sessions, ...
metadata:
  rex-stub: "2"
---
<!-- Installed by "rex skill setup". Remove it with "rex skill remove". -->

Run `rex __internal skill` and follow the guide it prints. The guide comes from
the installed Rex CLI, so it describes the commands available in that version.

If the command fails, the installed Rex version predates the guide. ...
```

The whole installed file is a pointer. The guidance lives in the binary that
prints it, so the installed copy cannot go stale in content, and the small
integer in its frontmatter only records which stub text was written. That floor
matters because the reverse case is real: an older binary that overwrites a
newer stub removes the pointer a newer release installed.

Workbay follows the same shape for installable skills.
`skills/<name>/SKILL.md` is the stub, carrying the skill's description and an
integer `metadata.version` revision, and `assets/skills/<name>.md` is the guide
`bay skills get` prints. The revision is bumped by one only when the stub text
changes; it is not a date and it is not a claim about the guidance. `bay skills
status` reports the result of comparing an installed stub with the bundled one,
`bay skills update` refreshes an older stub and `bay skills remove` deletes one.
A guide can also exist without a stub: `assets/skills/workbay-admin.md` is listed
by `bay skills list` and printed by `bay skills get`, is not installed into a
store, and is reached from the `workbay` guide with `bay skills get
workbay-admin`.

### Command-output limits

`bay skills get` prints the whole guide as the output of one command, so the
guide has to fit inside the window a harness gives that output before it
truncates or summarises it. The windows found on 2026-12-14:

| Harness | Default limit | Source |
|---|---|---|
| Claude Code | 30,000 characters | `bashOutputMaxChars`, added in v2.1.261 on 2026-09-04, clamped between 4,000 and 128,000; output past the limit is persisted to a file |
| Gemini CLI | 40,000 characters | `DEFAULT_TRUNCATE_TOOL_OUTPUT_THRESHOLD` in `packages/core/src/config/config.ts`; output above 20,000 tokens is also summarised |
| OpenAI Codex | 1 MiB buffer, about 10,000 tokens model-facing | `DEFAULT_OUTPUT_BYTES_CAP`, with a token-based policy applied to what the model sees |
| OpenCode | 2,000 lines or 50 KiB | `packages/opencode/src/tool/truncation.ts` |
| OpenHands | 30,000 characters | Out of scope; recorded for comparison |
| smolagents | 20,000 characters | Out of scope; recorded for comparison |

These defaults move under us. Gemini CLI dropped its threshold from 4,000,000
characters to 40,000, and Claude Code's setting itself is new in late 2026, so a
number recorded here is a snapshot rather than a property of the ecosystem. The
20 KiB cap on a guide is sized against the tightest default found on the date
checked, not against any promise about the future: it sits under Claude Code's
30,000 characters, the tightest in-scope limit, and near smolagents' 20,000
characters, the tightest found anywhere. A unit test fails when a guide exceeds
it, so the cap has to be revisited deliberately rather than quietly overrun.

## Implications for Workbay

Workbay follows the embedded bundle model: each installable skill's stub lives in
`skills/`, each guide lives in `assets/skills/`, and all are compiled into
`bay`. The seeded `AGENTS.md` points every agent at `bay skills get
working-in-a-bay` for the in-bay playbook and `bay skills get workbay` for the
command reference, and `workbay` points at `bay skills get workbay-admin` for
setup and maintenance, so a bay works without a prior install. Installing a
skill writes only its stub, and that stub sends the agent back to `bay skills
get`, so an installed copy cannot disagree with the running binary. `bay create`
warns once for each installed stub that is not the bundled one.

The multi-agent directory layout is left as a follow-up. `--dir` already covers
the common cases, and the `AGENTS.md` pointer covers harnesses that do not read
`.agents`.
