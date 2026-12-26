# Working in a workbay

A workbay is one task's workspace. It holds a `workbay.json` manifest and a
directory for each project the task needs. It is not a git repository. Agents
working in other bays have their own copies, so nothing in this bay is shared
with them.

## Orient

- The bay root is the nearest directory above you that contains
  `workbay.json`. Start there.
- Directories beside it are project checkouts unless you created them for
  scratch work. `AGENTS.md` and `workbay.json` hold agent guidance and bay
  state; leave them to `bay`.
- `bay skills get working-in-a-bay` prints this guide, and `bay skills get workbay`
  prints the reference for the commands used to operate a bay. Setup and
  maintenance commands are in `bay skills get workbay-admin`. All come from the
  installed `bay`, so they describe the commands that version has. This guide is
  about how to behave in the bay, and it assumes that reference.
- `bay config show` reports the workbays root and the configured project
  libraries.
- The bay's `AGENTS.md` applies everywhere in the bay. A project's own
  `AGENTS.md` applies inside that project; read it when you start work there.
- The bay has a short `summary` and a longer `description` in its manifest. Read
  them with `bay summary` and `bay description`; they say what the bay is for.
- The coordinator is whoever is responsible for this bay's lifecycle: it
  created the bay, decides when the task is complete, and closes it. While you
  are working here it is not you.

## Record what the bay is for

- Once you understand the task, set or update the bay's summary and
  description with `bay summary set` and `bay description set`. A parent session
  may have set them at creation; rewrite them when the task turns out to be
  different.
- The summary is one short line for `bay list`. The description holds the
  longer context, using multiple lines when useful. `set` without an argument
  reads stdin, so a heredoc works for multiline text.
- Use the commands, not a direct edit of `workbay.json`; they validate the
  values and take the bay lock. Do not edit or delete `.workbay.lock` either.
- Keep the summary useful to someone scanning the bay list, and update it when
  the task's purpose changes.

## Decide what the bay needs

- A project belongs in the bay if the task will read or change it.
- Add it as soon as you know. Do not work in a checkout outside the bay.
- Project names are the immediate children of the configured project libraries.
  `bay projects` lists them with their checkout paths. When two libraries hold
  the same name, `bay add` copies from the first; the other entry is marked
  shadowed. `bay config show` reports the configured libraries. Libraries are
  sources for bays, never workspaces; `bay libraries update` is the only command
  that writes to them.
- If the project is not in a library, add it by URL. Only `https://`, `ssh://`,
  and the scp-like `[user@]host:path` form are accepted. Local paths,
  `file://`, `git://`, and `ext::` are rejected.
- If you cannot tell which project the task needs, ask. Do not guess a URL.

## Add a project

```console
bay add daily-note-calendar
bay add git@github.com:owner/repo.git
```

- The project is created at `<bay>/<name>`, where the name is the last path
  segment of the URL without a trailing `.git`.
- A name copies the checkout from the first configured library that holds it.
  The copy starts at the library's fetched `origin` default when it has one,
  and at the local default branch otherwise. It keeps the library checkout's
  `origin` and gains a `local` remote pointing back at it.
- A URL is cloned from that remote, with `origin` set to it.
- An existing directory or file at the project's path is an error. Check what
  is there before removing anything.
- No project setup runs. Initialise submodules and install dependencies as the
  project's own instructions say.

## Work inside the project

- Branch, commit, and test the way the project requires.
- Leave `origin` alone. Do not push to `local`: it points at the library copy
  and exists so branches the copy dropped can be recovered.
- `bay status` reports what the projects in this bay hold that exists nowhere
  else: uncommitted and untracked files, stashes, branches no remote holds, a
  detached `HEAD`, and a project that cannot be read. It changes no reference,
  tracked file, or manifest, so run it as often as you like, from anywhere in
  the bay.
- A branch's commits are also stored when merging it into the remote's default
  branch would change nothing, which is what a squash merge leaves behind. The
  `local` remote does not count as a remote when the project has another one.
- A project copied from a checkout that had no remote of its own is judged
  against that checkout, so `bay status` can call it clean while nothing is on a
  server. It warns when that is the case.
- Work that exists only in this bay is why closing a bay is dangerous. Push
  finished work to a remote when the task calls for it.

## Hand off

- Run `bay status` and report what it says. It answers what is committed and
  pushed and what is not.
- Leave the work committed. Push branches that are ready.
- Say clearly what is committed and pushed, and what is not.
- Do not run `bay close`. The coordinator archives the bay after checking it,
  and it refuses while `status` finds anything.
- Do not run `bay prune`. It permanently deletes archived bays, and the
  coordinator decides when that happens.
- Scratch files at the bay root are fine to leave. They are archived with the
  bay.

## Do not

- Write into a project library by hand, another bay, or anything under
  `.archive`. Use `bay libraries update` to refresh a library.
- Edit `workbay.json`, `.workbay.lock`, or the bay's `AGENTS.md`.
- Create, close, restore, or configure this bay, or prune archived bays. Those
  are the coordinator's decisions, not yours.
- Recreate or rename a project directory to work around an error.
