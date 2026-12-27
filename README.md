# Workbay

A space for your agents to get messy.

Workbay (command `bay`) gives each task its own workbay, or "bay" for short: an
isolated directory that holds as many project checkouts as the task turns out
to need. Agents work inside the bay, across all of its projects, without
colliding with agents working on other tasks.

> [!CAUTION]
> This project is completely AI slop and only developed with my usage in mind. It's tested and I daily drive it, but I've never read the code and don't intend to.

## The Problem

Tasks regularly don't belong to one obvious repository, and they often need to
read and change several. A single agent can start in its best-guess project and
wander into other checkouts, but once several agent sessions run at the same
time they collide and write over each other's work.

Git worktrees are the usual answer, but they don't fit:

- They have to be managed per repository, and which repositories a task needs
  is rarely known in advance.
- A branch can only be checked out in one worktree at a time.
- Worktrees share more than they appear to. `refs/stash` is shared, so two
  agents stashing collide. Branch names are global, so two agents creating
  `fix-retry` collide. Concurrent fetches can fight over ref locks. Everything
  depends on the parent checkout staying put.

## The Approach

Workbay moves the isolation boundary up a level, from the repository to the
task.

- Starting a task creates a bay for it.
- The agent starts in the bay, works out which projects it is likely to need,
  and adds them. More projects can be added at any point, for example when a
  service change turns out to need an infrastructure change.
- Projects are added from their remotes or copied from checkouts on this
  machine, so each bay has its own refs, stash, and config, and every bay can
  check out `main` at the same time.
- The bay persists between sessions until the task is complete. Closing it
  checks that no unpushed or uncommitted work would be lost, then archives it.

`bay` handles the mechanics that must be correct every time. Deciding which
projects a task needs is left to the agent.

## Installation

Supported platforms are Apple silicon macOS, and Linux on x86_64 or aarch64.

### Homebrew

On macOS, and on Linux where Homebrew is installed:

```console
$ brew install Errorific/workbay/bay
$ bay skills install
```

Homebrew asks once whether to trust a third-party tap, and accepting is what
allows the formula to run. The
[`Errorific/homebrew-workbay`](https://github.com/Errorific/homebrew-workbay) tap
installs the same prebuilt archive that is described below, and Homebrew fetches
it with `curl`, so the binary never carries the `com.apple.quarantine` attribute
that stops macOS running a browser download.

### Archive

Every release publishes `bay` for Apple silicon macOS, and for x86_64 and aarch64
Linux linked statically against musl so the binary does not depend on the
distribution's glibc. Download with `curl` rather than a browser, which records
no quarantine attribute:

```console
$ version=<version>
$ target=aarch64-apple-darwin
$ curl -fLO "https://github.com/Errorific/Workbay/releases/download/v${version}/bay-${version}-${target}.tar.gz"
$ curl -fLO "https://github.com/Errorific/Workbay/releases/download/v${version}/SHA256SUMS"
$ shasum -a 256 --check --ignore-missing SHA256SUMS
$ tar -xzf "bay-${version}-${target}.tar.gz"
$ gh attestation verify "bay-${version}-${target}/bay" --repo Errorific/Workbay \
    --signer-workflow Errorific/Workbay/.github/workflows/release.yml
$ mkdir -p ~/.local/bin
$ install -m 755 "bay-${version}-${target}/bay" ~/.local/bin/bay
```

Set `target` to `x86_64-unknown-linux-musl` or `aarch64-unknown-linux-musl` for
Linux. On GNU coreutils the checksum command is
`sha256sum --check --ignore-missing SHA256SUMS`. The `gh attestation verify`
step needs the GitHub CLI and confirms the binary came from this repository's
release workflow. The archives are not signed or notarised, so a copy a browser
downloaded must have its attribute cleared before macOS will run it:

```console
$ xattr -d com.apple.quarantine ~/.local/bin/bay
```

### From source

Intel macOS and Windows are not built. Building from source works on any
platform and needs a Rust toolchain:

```console
$ cargo install --git https://github.com/Errorific/Workbay.git
```

### Shell integration

`bay` completes bay names, archived bay names, and the project names in your
configured libraries. Add one line to `~/.zshrc`, after zsh's completion setup,
then start a new shell:

```zsh
if command -v bay >/dev/null 2>&1; then eval "$(command bay shell init zsh)"; fi
```

The line also defines the function `bay cd` needs to move your shell into a
bay. `bay create --cd` and `bay restore --cd` use the same function to move it
into the bay they just put in place, and `bay close` uses it to take your shell
out of a bay it archived from under you. `bay restore` also uses it without
being asked, to keep a shell that is standing in the archive entry with the bay
it moved back. Only zsh is supported for now; `bay shell init --help` lists what
it accepts.
[Shell integration](docs/user/shell-integration.md) covers what it changes and
how to check it works.

### Requirements

`bay` has no runtime dependencies beyond `git` 2.38 or newer, which is what the
status check needs to merge a branch in memory. The Homebrew formula declares
that dependency, so Homebrew provides a git new enough for it. Each bundled agent
skill guide and each installable skill stub are compiled into the binary, so the
binary is the whole install, and `bay skills install` writes the stubs into
`~/.agents`.

## Usage

The initial command set:

| Command | Purpose |
|---|---|
| `bay create [slug] [--summary <text>] [--description <text>] [--cd\|--no-cd]` | Create a bay, its manifest, and its agent instructions |
| `bay add <url\|name> [--bay <slug>]` | Add a project to a bay, by URL or from a project library |
| `bay projects` | List the projects in the configured project libraries |
| `bay libraries update [--library <path>] [--threads <N>] [--continue-on-failure]` | Fetch and fast-forward projects in the configured project libraries |
| `bay list [--archived]` | List the bays in the workbays root, or the archived bays |
| `bay summary [set\|clear] [--bay <slug>]` | Read or update a bay's short single-line summary |
| `bay description [set\|clear] [--bay <slug>]` | Read or update a bay's longer description |
| `bay cd <slug>` | Move the shell into a bay, with the shell integration installed |
| `bay status [--bay <slug>]` | Report a bay and anything in its projects that exists nowhere else |
| `bay close [--bay <slug>] [--cd\|--no-cd]` | Archive a bay, refusing if `status` finds unsafe work |
| `bay restore <name> [--cd\|--no-cd]` | Put an archived bay back in the workbays root |
| `bay prune [--days <DAYS>] [--dry-run]` | Permanently remove archived bays older than the retention period |
| `bay skills list` | List every bundled agent skill and what it covers |
| `bay skills status` | Report whether each installable skill is installed, and how current |
| `bay skills get <name>` | Print a bundled agent skill's guide |
| `bay skills install` | Install the bundled agent skill stubs into `~/.agents` |
| `bay skills update` | Refresh installed agent skill stubs |
| `bay skills remove` | Remove installed agent skill stubs |
| `bay shell init <shell>` | Print the shell integration that completes bay names and enables directory changes |

The command set is landing one command at a time. Commands that act on an
existing bay target the one holding the working directory, and `bay add`,
`bay status`, `bay close`, `bay summary`, and `bay description` take
`--bay <slug>` to choose another. `bay cd` takes the bay it moves into as its
argument. `bay list` reports the bays that exist, so a bay can be found without
already knowing its name. Each bay can carry a one-line summary and a longer
description, written by a person or agent after the task is understood. `bay projects`
lists the checkouts in the configured project libraries, so a project name for
`bay add` can be found without listing those directories by hand. `bay add`
either clones from the URL it is given or copies a checkout from a project
library, starting from the project's fetched remote default when one exists.
`bay libraries update` refreshes those libraries in parallel by fetching each
project it attempts and fast-forwarding its default branch when safe, stopping
fresh starts at the failure threshold unless told to continue. Running a
project's setup is not implemented yet. `bay status` reports the bay it targets, its manifest, and what
each of its projects holds that exists nowhere else: uncommitted and untracked
files, stashes, branches with commits on no remote, a detached `HEAD`, and a
project with no remote to push to or one git cannot inspect. Files in the bay
root and directories that hold no git checkout are not reported yet.

Creating a bay:

```console
$ bay create fix-retry
✓ Created bay fix-retry at ~/workbays/fix-retry
```

When no slug is given, `bay create` generates one from three random words,
such as `oddly-calm-dog`, and retries when the name already exists among the
live bays. `--summary` and `--description` can record the bay's purpose at
creation; `--description -` reads stdin.

`bay create --cd` also moves the shell into the new bay, which needs the [shell
integration](#shell-integration). Setting `cd_after_create = true` in the
configuration makes that the default, and `--no-cd` overrides it for one run.
Without the integration the bay is still created and the command warns that the
shell did not move.

The bay also gets an `AGENTS.md` that primes an agent starting there. See
[Agent guidance](docs/design/agent-guidance.md).

Adding a project puts it in the bay under the repository's name. A URL is
cloned from the remote:

```console
$ bay add git@github.com:owner/repo.git --bay fix-retry
✓ Added project repo to ~/workbays/fix-retry/repo from git@github.com:owner/repo.git
```

The URL must be https or ssh (or the `user@host:path` form). A project whose
directory already exists is an error rather than being overwritten.

A name is copied from a project library, which is configured in
`~/.config/workbay/config.toml`. Each configured directory is one library, a
directory of project checkouts, and a library can be a working area kept by
hand or maintained pristine by other tooling:

```toml
[[project_library]]
path = "~/src"
```

```console
$ bay add daily-note-calendar --bay fix-retry
✓ Added project daily-note-calendar to ~/workbays/fix-retry/daily-note-calendar from ~/src/daily-note-calendar
```

The copy shares its file data with that checkout, starts on the project's
default branch with nothing uncommitted, and keeps the checkout's `origin` while
adding a `local` remote that points back at it. When `origin` has that branch,
the copy starts at `origin`'s last fetched commit even if the library's local
branch is behind, ahead, or diverged; unpushed local commits stay in the
library. Only the immediate children of each configured library are searched.

`bay projects` lists every checkout in the configured libraries and where it
lives. Rows are ordered by name and then by library order, so the row `bay add`
uses comes first. A later library's checkout with the same name stays in the
listing, marked as shadowed by the earlier path. Entries that are not checkouts
of their own are left out, missing libraries are skipped, and a library
directory configured more than once, including through a symlink alias, is
read once at its first configured path:

```console
$ bay projects
  Name   Path
  alpha  ~/src/alpha
  beta   ~/src/beta
  beta   ~/alt/beta (shadowed by ~/src/beta)

3 projects
```

`bay libraries update` refreshes those checkouts in parallel, updating at most
`library_update_threads` projects at once (5 by default). Each started project
with an `origin` is fetched, and its local default branch is fast-forwarded
when safe, including checkouts shadowed by an earlier library. A checkout that
is busy, dirty, ahead, or diverged is left on its branch after the fetch and
reported with the reason. A library directory configured more than once,
including through a symlink alias, is read once at its first configured path.
`--library <path>` restricts the run to one configured library and can be
repeated; a leading `~` expands and an unconfigured path is an error.
`--threads <N>` overrides the thread count for one run:

```console
$ bay libraries update
✓ alpha updated (main)
✓ beta already up to date (main)
- gamma fetched; main not updated: the working tree has changes
- delta skipped: no origin remote
4 projects: 1 updated, 1 up to date, 1 fetched only, 1 skipped
```

A project failure does not stop the rest by itself: the report is printed and
the command exits nonzero after it. After `library_update_failure_threshold`
failed projects (4 by default), update stops starting new projects, lets
in-flight projects finish, reports the threshold reached and the untouched
count on stderr, and exits nonzero. The summary and JSON failure count keep the
actual failed touched projects, which in-flight work can raise above the
threshold. `--continue-on-failure` attempts every project instead. `--json`
reports the touched projects in discovery order, the failure count and failure
details, whether the run aborted, and how many projects were not attempted.
Update is the only command that writes to a library.

Listing the bays takes no name. The `@` marks the bay the working directory is
in, the date is when the bay was created, and Summary shows the bay's summary
or the first line of its description when it has no summary:

```console
$ bay list
  Name            Created     Summary
@ fix-retry       2026-12-01  Retry failed invoice imports
  invoice-import  2026-12-01  -

2 bays in ~/workbays
```

A bay's purpose can be recorded once it is known. `bay summary` and
`bay description` read it, `set` writes it, and `clear` removes it. `set`
without an argument reads stdin, which is convenient for a multiline
description:

```console
$ bay summary set "Retry failed invoice imports" --bay fix-retry
✓ Set summary for bay fix-retry
$ bay description set --bay fix-retry <<'EOF'
Investigate the retry path after a provider timeout.
Add a regression test for the duplicate charge case.
EOF
✓ Set description for bay fix-retry
```

The summary is single-line and limited to 180 characters; the description is
free-form multiline text. Asking for an unset value fails on stderr, and
`--json` reports the bay record with whichever fields are set.

`bay list --archived` reports the archive instead, where each row's name is the
argument `bay restore` takes:

```console
$ bay list --archived
  Name                       Archived    Summary
  20261201T094822Z-old-task  2026-12-01  Old invoice import cleanup

1 archived bay in ~/workbays/.archive
```

`bay list` reads directory entries and manifests and nothing else. It runs no
git command and reports no project status. A directory that is not a bay is
reported on stderr rather than listed, and a missing root is an empty listing
rather than an error.

Moving the shell into a bay takes its name, and needs the shell integration
installed:

```console
$ bay cd fix-retry
$ pwd
/home/woba/workbays/fix-retry
```

It prints nothing, because the shell being in the bay is the report. Without the
integration there is no shell to move, so the command fails and names the line
to install.

Closing it moves it out of the way rather than deleting it, so a mistake costs
a restore rather than the work. It refuses while a project still holds work that
is not stored anywhere else, naming what it found:

```console
$ bay close --bay fix-retry
bay: refusing to close bay /home/woba/workbays/fix-retry: repo has 2 uncommitted changes; use --force to archive it anyway
```

Once nothing is left, or with `--force`, the bay is archived:

```console
$ bay close --bay fix-retry
✓ Archived bay fix-retry to ~/workbays/.archive/20261117T221412Z-fix-retry
```

`bay close` targets the bay the working directory is in unless `--bay` names
another. A `--force` close archives a bay that `status` reports as unsafe to
discard, and says what it discarded.

Closing a bay you are inside leaves your shell holding a directory that no
longer exists, so `bay close` moves the shell to your home directory by default,
which needs the [shell integration](#shell-integration). Without it the bay is
still archived, the shell stays where it is, and the command warns that the
working directory now points into the archive. `--no-cd` leaves the shell where
it is, `--cd` asks for the move for one run, and `cd_after_close = false` turns
it off. `cd_after_close_target` moves the shell somewhere other than home.

Putting a bay back takes the name it was archived under:

```console
$ bay restore 20261117T221412Z-fix-retry
✓ Restored bay fix-retry to ~/workbays/fix-retry
```

The bay returns under the name it had before the archive date, and the command
refuses if something already holds that name.

`bay restore --cd` also moves the shell into the restored bay, which needs the
[shell integration](#shell-integration). Setting `cd_after_restore = true` in
the configuration makes that the default, and `--no-cd` overrides it for one
run. Without the integration the bay is still restored and the command warns
that the shell did not move. A shell standing in the archive entry being
restored follows the bay back to its live path without being asked, because the
directory it holds is the one the restore renames.

Archived bays are not kept forever. `bay prune` removes archived bays that were
archived more than the retention period ago, permanently. The retention is
`archive_retention_days`, which defaults to 30 days, and `--days` overrides it
for one run:

```console
$ bay prune --dry-run
Would prune archived bay fix-retry at ~/workbays/.archive/20261117T221412Z-fix-retry
Would prune 1 archived bay older than 30 days from ~/workbays/.archive
```

`--dry-run` reports the same candidates without deleting anything. Age comes
from each archived bay's manifest `archived_at`; an entry whose archive date is
missing or invalid, or that is not a bay, is reported and kept. If the shell is
inside an entry being removed, the command warns before deleting it.

`bay status` and every other bay record include `summary` and `description`
when set and omit them when unset. `bay cd` and `bay shell init` are the only
commands without `--json`, because neither reports a result a tool would read: one moves the shell, the other prints
integration for a person to evaluate.

### Agent guidance

`bay create` writes an `AGENTS.md` into the bay's root. It tells an agent that
the directory is a workbay, what the project checkouts are, where it is safe to
write, that it should load the `working-in-a-bay` skill before adding projects,
and that creating or closing bays is not its decision. The bundled guidance
also tells agents to record a bay's purpose with `bay summary` and
`bay description`, which they may update through those commands. The text is built in for
now and will become configurable.

`bay` bundles three skills. `workbay` is the reference for the commands used to
operate a bay and the rules behind them. `working-in-a-bay` is the conduct
playbook for doing a task inside one, and it assumes the reference.
`workbay-admin` is a guide-only skill for setup and maintenance commands
(`bay config`, `bay skills` management, `bay shell init`, and `bay cd`); it has
no stub, so it is not installed and is reached from `workbay` with
`bay skills get workbay-admin`. What `bay skills install` writes into a store is
a stub for each installable skill: a short file that tells an agent to run
`bay skills get <name>` and follow the guide it prints. The guide is compiled
into the binary, so an installed copy cannot go stale in content and the binary
is the only source of guidance.

```console
$ bay skills install
✓ Installed workbay skill 2 to ~/.agents/skills/workbay/SKILL.md
✓ Installed working-in-a-bay skill 1 to ~/.agents/skills/working-in-a-bay/SKILL.md
```

`bay skills install --dir <dir>` writes to another skill store, and `--force`
replaces a different file at the same path. `bay skills update` refreshes an
installed stub, and refuses one that is newer, or one it cannot account for,
without `--force`. `bay skills status` reports each stub as `not installed`,
`current`, `older`, `newer`, or `unexpected`. `bay skills remove` deletes
installed stubs, and reports a skill that is not installed as a success.

The revision in a stub is a plain integer, bumped when the stub text changes. It
is not a date and says nothing about how current the guidance is; it only stops
an older `bay` from replacing a newer stub. `bay create` warns for each installed
stub that is older, newer, or unrecognised, and says nothing when a skill is not
installed. `check_installed_skills = false` in the configuration turns that check
off, along with the store read behind it; it changes nothing about `bay skills
status`, which reports the store when it is asked.

A bay does not need a skill to be installed: its `AGENTS.md` loads the guides
bundled in the binary with `bay skills get working-in-a-bay` and `bay skills get
workbay`, and `workbay` points at `bay skills get workbay-admin`. `bay skills
list` is the catalog of skills those commands print.

### Configuration

User settings live in `$XDG_CONFIG_HOME/workbay/config.toml`, falling back to
`~/.config/workbay/config.toml` when it is unset or not an absolute path.
`workbays_root` sets the directory that holds bays and defaults to
`~/workbays`, and `archive_retention_days` sets how many days `bay prune` keeps
archived bays, defaulting to 30. `library_update_threads` sets how many projects
`bay libraries update` works on at once and defaults to 5, while
`library_update_failure_threshold` sets how many failed projects stop new
projects from starting and defaults to 4; both must be positive integers, and
`--threads` and `--continue-on-failure` override their behavior for one run.
`cd_after_create` makes `bay create` move the shell into the new bay and
`cd_after_restore` makes `bay restore` do the same for the restored bay; both
default to `false`. `cd_after_close` makes `bay close` move the shell
out of a bay it archived from under it, which defaults to `true`, and
`cd_after_close_target` names the directory it moves to, which defaults to `~`.
`check_installed_skills` decides whether `bay create` checks the installed skill
stubs and warns about them, which defaults to `true`, and governs nothing
besides that check.
`bay config show` marks every setting with whether the file set it or it came
from the default. `bay config update` rewrites the file from the current
template, keeping the settings the file names, library order, and settings this
version does not recognise, while replacing custom comments with the template's
comments. Unknown settings are kept before any `project_library` tables so they
stay top-level. `--print` prints the result instead of writing it, `--output-file
<path>` writes it to another path, and `--json` reports the result. `--print`
with `--json` returns the rendered text in a `config` field.

| Command | Purpose |
|---|---|
| `bay config init` | Write a starter configuration file |
| `bay config update` | Rewrite the configuration from the current template, keeping its settings |
| `bay config show` | Report the effective configuration and the file it came from |

See [Configuration](docs/design/configuration.md) for the loading and path
rules.

## Further Reading

- [ARCHITECTURE.md](ARCHITECTURE.md) -- how the system fits together
- [CONTRIBUTING.md](CONTRIBUTING.md) -- how to work on Workbay
- [CHANGELOG.md](CHANGELOG.md) -- notable changes in each release
- [docs/](docs/) -- user guides, design specifications, decisions, and research

## License

Workbay is released under the [MIT License](LICENSE).
