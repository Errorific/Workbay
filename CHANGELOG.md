# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.0] - 2026-12-28

### Added

- `bay config update` rewrites the configuration from the current documented
  template. Every setting the file names stays written as an active line in its
  documented place, including a value that equals its default, while
  `project_library` order and entry fields are kept. Custom comments are
  replaced by the template; settings the running version does not recognise
  are re-serialised after the documented scalar settings and before any
  `project_library` tables so they remain top-level. The existing
  file is parsed and validated before any output, and its permissions are kept
  when it is replaced atomically. `--print` prints the updated configuration
  instead of writing it, and with `--json` the rendered text is returned in a
  `config` field. `--output-file <path>` writes to another file whose parent
  directory must exist, and cannot be combined with `--print`. Writes refuse
  symbolic links and a missing configuration file points at `bay config init`.
- `bay libraries update` updates projects in parallel using at most
  `library_update_threads` worker threads (default 5), which `--threads <N>`
  overrides for one run. Project discovery stays sequential, a library
  directory configured more than once, including through a symlink alias, is
  read once at its first configured path, each distinct checkout is touched
  once, human lines print as projects finish, and `--json` keeps `projects` in
  discovery order. Both settings are reported by `bay config show` and
  documented in the seeded configuration file; zero is rejected with an error
  naming the setting.
- `library_update_failure_threshold` (default 4) stops `bay libraries update`
  from starting new projects once that many touched projects fail, while
  in-flight projects finish and report. Touched results and the summary still
  print, untouched projects are omitted, and the command exits nonzero with an
  abort message naming the threshold reached and the number of projects not
  attempted. In-flight failures can raise the actual failed touched count above
  the threshold; the human summary and JSON keep that actual count.
  `--continue-on-failure` disables the abort for one run. Every update report,
  including `--json`, now carries `failed_count`, `failed_projects` (`name`,
  `path`, and `reason` when present), `aborted`, and `not_attempted` alongside
  the touched `projects`.

## [0.4.0] - 2026-12-26

### Added

- Bays can record a short single-line `summary` and a longer free-form
  `description` in `workbay.json`. `bay summary` and `bay description` read,
  set, and clear them, and `bay create` accepts `--summary` and `--description`
  (with `--description -` reading stdin). Values are trimmed, empty values are
  rejected, the summary rejects control characters and Unicode line or
  paragraph separators and is limited to 180 Unicode characters, and the
  description keeps newlines and tabs while rejecting other control characters.
  Getters fail when unset; `--json` returns the shared bay record with set
  fields present and unset fields omitted. `bay list` shows the summary,
  falling back to the first line of the description, truncated to 60
  characters, including in archived listings. Hand-edited invalid, untrimmed,
  or empty manifest values warn on stderr while remaining readable; readers
  expose trimmed values.
  Manifest mutations now serialise through a persistent `.workbay.lock`
  sidecar with a 30-second timeout, and `bay close` and `bay restore` hold the
  lock across their manifest write and directory rename so description updates
  are not lost.
- `bay libraries update [--library <path>] [--json]` fetches every project
  with an `origin` in the configured project libraries and fast-forwards its
  local default branch when safe, including checkouts shadowed by an earlier
  library. A project without an `origin` is skipped. A checkout that is busy,
  dirty, ahead, diverged, has its default branch checked out in another
  worktree, or whose fast-forward would overwrite ignored or untracked files keeps its
  branch after the fetch and is reported with the reason. `--library` takes a
  configured library path, may be repeated, and accepts a leading `~`; an
  unconfigured path is an error. The human output is one line per project plus
  a summary, `--json` reports each project's `name`, `path`, `branch`,
  `status`, and `reason`, and fetch or update failures still print the full
  report before exiting nonzero. Update runs sequentially and never switches
  branches, stashes, cleans, rebases, or updates submodules.

### Changed

- Breaking: `bay add`, `bay status`, and `bay close` take an optional
  `--bay <slug>` option instead of a positional bay slug, and reject a
  positional bay. Without `--bay` they still target the bay holding the working
  directory. `bay cd <slug>`, `bay create [slug]`, and `bay restore <name>`
  keep their positional arguments. The bundled `workbay` guide and shell
  completion follow the option.
- `bay add <name>` now starts a copied project's local default branch at the
  fetched `refs/remotes/origin/<default>` commit when `origin` has that branch,
  instead of copying the library checkout's local default branch. The source is
  unchanged and its unpushed commits remain recoverable through the copy's
  `local` remote. Without an `origin` ref the copy keeps using the local branch.

## [0.3.0] - 2026-12-21

### Added

- `bay prune [--days <N>] [--dry-run]` permanently removes archived bays that
  were archived more than the retention period ago. Retention comes from the
  `archive_retention_days` setting, which defaults to 30 days and is reported by
  `bay config show` and documented in the seeded configuration file; `--days`
  overrides it for one run. Age is read only from the manifest's `archived_at`.
  Entries without a valid archive date, or that are not bays, are reported and
  kept. `--dry-run` reports the same candidates without removing anything, the
  command warns before removing a directory the shell is inside, and the first
  removal failure aborts the run naming what was already removed. `--json`
  reports `dry_run`, `days`, `cutoff`, `archive`, `bays`, and `warnings`.
- `bay projects` lists every checkout in the configured project libraries with
  its path, ordered by name and then by library order. A later library's
  checkout of the same name is kept and described as shadowed by the earlier
  path. `--json` reports each project's `name`, `path`, and `shadowed_by` when
  shadowed.
- `bay create` takes an optional slug. With no slug, it generates a name from
  three distinct random lowercase English words of 3 to 7 letters each joined by
  hyphens, such as `oddly-calm-dog`, giving at most 23 characters. A generated
  name that collides with an existing live path is replaced with another, up to
  32 attempts. A supplied slug keeps the 64-character grammar and the error for
  an existing path.
- Each published binary carries a build provenance attestation, verifiable
  with `gh attestation verify` against the repository and release workflow.

### Changed

- The command reference is split so the `workbay` guide stays under the 20 KiB
  output cap. Setup and maintenance commands (`bay config`, `bay skills`, `bay
  shell init`, and `bay cd`) move to a guide-only `workbay-admin` skill, reached
  with `bay skills get workbay-admin` from the command table in `workbay`.
  `bay skills list` and `get` include the new guide; `bay skills install`,
  `status`, `update`, `remove`, and `bay create` warnings continue to cover
  only the two stubbed skills.

## [0.2.0] - 2026-12-14

### Added

- A Homebrew tap, `Errorific/workbay`, installs `bay` on Apple silicon macOS and
  on Homebrew for Linux with `brew install Errorific/workbay/bay`, and upgrades
  it with `brew upgrade`. The formula installs the published archives rather
  than building them.
- `bay shell init zsh` prints the shell integration to evaluate from a startup
  file. It completes live bay names, archived bay names, and the project names
  in the configured libraries, and it defines the wrapper a command needs to
  change the working directory of the shell that ran it. The README and
  `bay shell init --help` name the line to add.
- `bay cd <slug>` moves the shell into a bay, and completes bay names. It needs
  the shell integration: without it there is no shell to move, so the command
  fails and names the line to install.
- `bay create --cd` moves the shell into the bay it just created, and
  `bay create --no-cd` leaves the shell where it is. The `cd_after_create`
  setting makes the move the default and defaults to off. A create that cannot
  move the shell still succeeds, and warns that it did not move, naming the bay
  it created.
- `bay restore --cd` moves the shell into the bay it just restored, and
  `bay restore --no-cd` leaves the shell where it is. The `cd_after_restore`
  setting makes the move the default and defaults to off. A restore that cannot
  move the shell still succeeds, and warns that it did not move, naming the bay
  it restored.
- `bay config show` reports the new `cd_after_create` and `cd_after_restore`
  settings, in both the human and `--json` forms, and the seeded configuration
  file documents them.
- `bay close --cd` moves the shell out of a bay it archived from under the
  shell, and `bay close --no-cd` leaves the shell where it is. The
  `cd_after_close` setting decides when neither flag is given, and defaults to
  on: a close that would leave the shell holding a directory that no longer
  exists moves it to `cd_after_close_target`, which defaults to the home
  directory. A shell that cannot be moved still leaves the bay archived, and the
  warning names where the shell belongs. A close that was asked to move the
  shell, by `--cd` or by `cd_after_close` being written in the configuration,
  also reports why it could not. The `cd_after_close_target` setting and the
  seeded configuration file document both settings.
- `bay skills status` reports the state of each bundled skill in a skill store:
  not installed, current, older, newer, or unexpected, with the installed and
  bundled revisions.
- `bay skills remove` deletes the installed skill stubs, reports a skill that is
  not installed as a success so cleanup can be scripted, and leaves a symlinked
  `SKILL.md`'s target alone.
- The `check_installed_skills` setting turns off the check `bay create` makes of
  the installed skill stubs, which is the warning it prints about each stub that
  is not the bundled one. It defaults to on and governs only that automatic
  check: the `bay skills` commands read and write the store whatever it says.
  `bay config show` reports it in both forms, and the seeded configuration file
  documents it.

### Changed

- The README installs with `curl` rather than a browser download, and the
  `xattr` step now appears only for a copy that a browser downloaded. A copy
  fetched by a browser is quarantined, which macOS responds to by killing the
  unsigned binary rather than by prompting.
- `bay restore` now follows the bay when the shell is standing in the archive
  entry it restores. That entry is renamed, so the shell would otherwise hold a
  path that no longer exists. `cd_after_restore` still decides only the move
  into a bay the shell was not inside, `--no-cd` declines either move, and a
  restore that cannot move the shell warns that the working directory is gone
  and names the bay's live path.
- `bay config show` marks every setting with whether the configuration file set
  it or it came from the default, in both the human and `--json` forms, so the
  `cd_after_close` default and the same value written down can be told apart.
  The `--json` record gains a `set` array naming the settings the file named.
- A path setting written as a bare `~` is reported as the home directory without
  a trailing separator, in `bay config show` and in the directory a command asks
  the shell to change into.
- An installed skill is now a stub rather than a copy of the guidance. The stub
  tells an agent to run `bay skills get` and follow the guide that prints, and
  the guide comes from the installed `bay`, so an installed copy can no longer
  go stale in content.
- A skill's `metadata.version` is a plain integer revision instead of a date.
  It is bumped when the stub text changes and orders installed stubs only, so an
  older `bay` does not replace a newer stub.
- `bay skills get` prints the guide, without frontmatter. `bay skills list` is
  the catalog of skills `bay skills get` can print, and no longer takes `--dir`.
- `bay skills list --json` now reports only `name` and `description` for a
  skill: both `version` and the `installed` object are gone. The state of a
  store is reported by `bay skills status --json` instead, which reports
  `name`, `path`, `state`, `installed_revision`, `bundled_revision`, and
  `reason`, the explanation for an `unexpected` state and `null` otherwise.
  `bay skills get --json` no longer reports `version`, and its `content` now
  holds the guide rather than the whole file including frontmatter. The other
  `bay skills` records report a `revision` in place of the string `version`,
  which is `null` when `bay skills remove` found no integer revision, and
  `bay skills remove` reports `removed` in place of `changed`.
- Anything `bay` cannot account for in a skill store, such as a file with no
  readable frontmatter, an unreadable file, or a revision it cannot compare, is
  now refused by `bay skills update` and `bay skills remove` instead of being
  overwritten. `bay skills install --force` replaces such a file and
  `bay skills remove --force` deletes it, including an empty directory where the
  stub belongs, a link that does not resolve to a regular file, or anything else
  occupying the skill's own directory. A directory holding anything is still
  refused, because `bay` never deletes a directory recursively. An installed
  stub whose revision matches the bundled one but whose text differs is one of
  the files `bay` cannot account for.

## [0.1.0] - 2026-12-02

The first release.

### Added

- `bay create` creates a bay, its manifest, and the `AGENTS.md` that primes an
  agent starting there.
- `bay add` populates a bay by cloning a repository URL, or by copying a
  checkout from a directory configured as a project library.
- `bay list` reports the bays in the workbays root, and the archived bays with
  `--archived`.
- `bay status` reports a bay and anything in its projects that exists nowhere
  else: uncommitted and untracked files, stashes, branches with commits on no
  remote, a detached `HEAD`, and a project with no remote that git can inspect.
- `bay close` archives a bay, refusing while `bay status` finds work that exists
  nowhere else.
- `bay restore` puts an archived bay back in the workbays root.
- `bay skills list`, `bay skills get`, `bay skills install`, and
  `bay skills update` report, print, install, and refresh the two bundled agent
  skills.
- `bay config init` writes a starter configuration, and `bay config show`
  reports the configuration in effect and the file it came from.
- Commands that report a result accept `--json` for machine-readable output.
- Prebuilt binaries for x86_64 and aarch64 Linux, linked statically against musl
  so they do not depend on the distribution's glibc, and for Apple silicon
  macOS.

[unreleased]: https://github.com/Errorific/Workbay/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/Errorific/Workbay/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Errorific/Workbay/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Errorific/Workbay/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Errorific/Workbay/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Errorific/Workbay/releases/tag/v0.1.0
