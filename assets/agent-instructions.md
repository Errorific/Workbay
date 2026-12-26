# Workbay

You are starting in a workbay: one task's workspace, holding as many project
checkouts as the task needs. It is not a git repository. Its name is the name of
this directory.

## What is here

- `workbay.json` records when the bay was created and what it is for. Leave it
  to `bay`; record its purpose with `bay summary set` and
  `bay description set`.
- Directories beside it are full checkouts of projects, with their own
  branches, stash, and config. Anything you create for notes or output is not a
  project.
- The `working-in-a-bay` skill is the playbook for working here. Read it with
  `bay skills get working-in-a-bay` before you add a project or move between
  projects. The `workbay` skill covers the commands used to operate a bay;
  `bay skills get workbay` prints it, and `bay skills get workbay-admin` prints
  the setup and maintenance reference.

## Working safely

- Notes, scratch files, and output belong in this directory, outside the project
  checkouts, so they cannot be committed by accident.
- Work inside this bay only. Do not modify a project library, another bay, or
  anything under `.archive` by hand; `bay libraries update` is the only command
  that writes to a library.
- If this directory is under `.archive`, the bay has been archived. Do not work
  there; ask whoever manages bays to restore it.
- A project's own `AGENTS.md` applies inside that project. Where it disagrees
  with this file about that project, follow the project.
- Do not edit `workbay.json`, `.workbay.lock`, or this file; they belong to
  `bay`.
- Do not run `bay close`. Creating, closing, restoring, and configuring this
  bay are decisions for whoever manages bays, made after work is pushed. Leave
  committed work pushed, or say clearly what is still only in this bay, which
  `bay status` reports.

## Projects

- Add a project when the task needs it: `bay add <name>` for a project in a
  configured library, `bay add <url>` for a remote.
- Prefer adding a project to working in a checkout outside the bay.
