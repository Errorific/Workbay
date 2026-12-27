use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::Error;
use crate::git;

use super::{Copied, HOOKS_DISABLED, LOCAL_REMOTE, Name, Project, busy_marker};

/// Branch names looked for when the repository records no default of its own.
const FALLBACK_BRANCHES: &[&str] = &["main", "master"];

/// Copy options that clone file data rather than duplicate it where the
/// filesystem supports it.
///
/// Both fall back to a full copy by themselves, so a destination filesystem
/// without copy-on-write still gets a usable project, just at full cost.
#[cfg(target_os = "macos")]
const COPY_OPTIONS: &[&str] = &["-R", "-c"];
#[cfg(not(target_os = "macos"))]
const COPY_OPTIONS: &[&str] = &["-R", "--reflink=auto"];

/// Finds the first library that holds a repository by this name.
///
/// Only the immediate children of each library are considered, so a library is
/// a directory of projects and never a tree to search. A missing library is
/// skipped rather than reported, so one configuration works on a machine where
/// not every library exists.
pub fn find(libraries: &[PathBuf], name: &Name, config_path: &Path) -> Result<Project, Error> {
    for library in libraries {
        let candidate = library.join(name.as_str());
        if git::is_checkout(&candidate) {
            return Ok(Project {
                path: candidate,
                name: name.as_str().to_owned(),
            });
        }
    }

    if libraries.is_empty() {
        return Err(Error::ProjectLibraryEmpty {
            name: name.as_str().to_owned(),
            path: config_path.to_path_buf(),
        });
    }

    Err(Error::ProjectNotFound {
        name: name.as_str().to_owned(),
        searched: libraries
            .iter()
            .map(|library| library.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
    })
}

/// Refuses a source that is being modified, holds nothing to copy, or keeps git
/// state outside itself.
///
/// All are checked before the destination exists, so a refusal leaves nothing
/// behind.
pub(crate) fn check_source(project: &Project) -> Result<(), Error> {
    let git_dir = project.path.join(".git");
    if let Some(marker) = busy_marker(&project.path) {
        return Err(Error::ProjectBusy {
            path: project.path.clone(),
            marker: marker.to_owned(),
        });
    }

    if git::line(&project.path, &["rev-parse", "--verify", "HEAD"]).is_err() {
        return Err(Error::ProjectWithoutCommits {
            path: project.path.clone(),
        });
    }

    // A link is copied as a link, so the copy would write into the source. Any
    // entry can be one, and git adds new ones, so they are all checked rather
    // than a list of the ones this version knows. `hooks` is the exception: a
    // shared hooks directory is harmless, because the copy disables hooks.
    let entries = fs::read_dir(&git_dir).map_err(|source| Error::ReadGitDirectory {
        path: git_dir.clone(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| Error::ReadGitDirectory {
            path: git_dir.clone(),
            source,
        })?;
        if entry.file_name() == "hooks" {
            continue;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
            return Err(Error::ProjectGitStateShared {
                path: project.path.clone(),
                entry: entry.path(),
            });
        }
    }

    Ok(())
}

/// Copies a project into `destination`, which must exist and be empty.
///
/// The copy is left on the repository's default branch, at `origin`'s
/// remote-tracking commit when `origin` has that branch and at the source's
/// local branch otherwise, with the source's other local branches, stashes
/// and reflogs dropped, so it starts as clean as a clone and holds only the
/// branch the project works on.
pub(crate) fn copy(project: &Project, destination: &Path) -> Result<Copied, String> {
    copy_entries(&project.path, destination)?;
    ensure_destination(destination)?;
    drop_worktree_registrations(destination)?;

    let branch = switch_to_default(destination)?;
    prune(destination, &branch)?;
    clean(destination)?;
    tidy_submodules(destination)?;

    let origin = origin_url(destination);
    add_local_remote(destination, &project.path)?;
    let has_remote = record_local_branches(destination)?;
    ensure_clean(destination)?;

    Ok(Copied { origin, has_remote })
}

/// Copies every top-level entry that holds a tracked file, and `.git`.
///
/// Everything else at the top level is untracked: ignored build output,
/// caches, and scratch files. Leaving them out is what makes the copy cheap,
/// and it keeps another checkout's state out of the bay.
fn copy_entries(source: &Path, destination: &Path) -> Result<(), String> {
    // `.git` is a precondition rather than one of the tracked entries. Without
    // it the copy is not a repository at all, and the commands that follow
    // would find whatever repository encloses the bay.
    let git_dir = source.join(".git");
    if fs::symlink_metadata(&git_dir).is_err() {
        return Err(format!("the source has no {}", git_dir.display()));
    }
    copy_entry(&git_dir, destination)?;

    for entry in top_level_entries(source)? {
        let from = source.join(&entry);
        if fs::symlink_metadata(&from).is_err() {
            // Tracked, but deleted in the working tree. Switching to the
            // branch restores it, so there is nothing to copy.
            continue;
        }
        copy_entry(&from, destination)?;
    }

    Ok(())
}

/// Confirms the copy is its own repository before anything writes to it.
///
/// Git finds a repository by walking up from the working directory, so a copy
/// that somehow lost its `.git` would have the commands that follow run
/// against whatever repository encloses the bay.
fn ensure_destination(destination: &Path) -> Result<(), String> {
    let top = git::line(destination, &["rev-parse", "--show-toplevel"])?;
    let path = fs::canonicalize(destination)
        .map_err(|source| format!("reading {}: {source}", destination.display()))?;

    if git::canonical(Path::new(top.as_str())).as_deref() == Some(path.as_path()) {
        Ok(())
    } else {
        Err(format!(
            "the copy is not a repository of its own: git reports {top}"
        ))
    }
}

/// Drops registrations for worktrees that belong to the checkout copied from.
///
/// A linked worktree keeps its administrative files, including absolute paths
/// into the source, in `<git dir>/worktrees`. Copied, they make `git worktree
/// list` in the bay name checkouts outside it. `git worktree prune` keeps them
/// while the checkouts they name still exist, so the directory is removed.
/// Submodules keep their git directories under `.git/modules`, at any depth.
fn drop_worktree_registrations(destination: &Path) -> Result<(), String> {
    drop_worktrees(&destination.join(".git"))
}

/// Removes `worktrees` from a git directory and from those of its submodules.
fn drop_worktrees(git_dir: &Path) -> Result<(), String> {
    let worktrees = git_dir.join("worktrees");
    match fs::remove_dir_all(&worktrees) {
        Ok(()) => {}
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(format!("removing {}: {source}", worktrees.display())),
    }

    // A linked module directory would take the walk outside the copy, and
    // removing anything there would reach into the source.
    let modules = git_dir.join("modules");
    if !git::is_real_directory(&modules) {
        return Ok(());
    }

    let entries = match fs::read_dir(&modules) {
        Ok(entries) => entries,
        Err(source) => return Err(format!("reading {}: {source}", modules.display())),
    };

    for entry in entries {
        let entry = entry.map_err(|source| format!("reading {}: {source}", modules.display()))?;
        let path = entry.path();
        // Git only creates directories here, and a link would take the walk
        // and the copy's submodules outside the destination.
        if !git::is_real_directory(&path) {
            return Err(format!(
                "{} is not a directory, so the copy is not self-contained",
                path.display()
            ));
        }
        drop_worktrees(&path)?;
    }

    Ok(())
}

/// The names of the top-level entries that hold at least one tracked file.
fn top_level_entries(source: &Path) -> Result<BTreeSet<OsString>, String> {
    let output = git::output(source, &["ls-files", "-z"])?;
    let mut entries = BTreeSet::new();

    for path in output.stdout.split(|byte| *byte == 0) {
        let Some(first) = path.split(|byte| *byte == b'/').next() else {
            continue;
        };
        if !first.is_empty() {
            entries.insert(OsStr::from_bytes(first).to_owned());
        }
    }

    Ok(entries)
}

/// Copies one path into `destination`, sharing file data where the filesystem
/// supports it.
fn copy_entry(source: &Path, destination: &Path) -> Result<(), String> {
    let output = Command::new("cp")
        .args(COPY_OPTIONS)
        .arg("--")
        .arg(source)
        .arg(destination)
        .output()
        .map_err(|source| format!("running cp: {source}"))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        Err(format!("cp exited with {}", output.status))
    } else {
        Err(lines.join("; "))
    }
}

/// Switches the copy to the repository's default branch.
///
/// When `origin` has that branch, the copy's local branch starts at the
/// remote-tracking commit whatever the source's local branch holds. Otherwise
/// it uses the local branch copied from the source. Submodules are left alone.
/// The copy carries the source's configuration, and `submodule.recurse` would
/// otherwise make the switch update them, which can fetch and would hide a
/// submodule that disagrees with the branch.
fn switch_to_default(destination: &Path) -> Result<String, String> {
    let branch = default_branch(destination)?;
    let remote_ref = format!("refs/remotes/origin/{branch}");

    if has_ref(destination, &remote_ref) {
        run_hookless(
            destination,
            &[
                "switch",
                "--force",
                "--no-recurse-submodules",
                "-C",
                &branch,
                &remote_ref,
            ],
        )?;
    } else {
        run_hookless(
            destination,
            &["switch", "--force", "--no-recurse-submodules", &branch],
        )?;
    }

    Ok(branch)
}

/// The branch a copy starts on.
///
/// The remote's recorded default comes first, because that is the project's
/// own answer and covers repositories whose default is neither `main` nor
/// `master`. It is only used when the branch is actually there, so a stale
/// record falls through instead of failing. Nothing consults the remote, so
/// this reads what the checkout already knows.
pub(super) fn default_branch(destination: &Path) -> Result<String, String> {
    if let Some(branch) = origin_default(destination)
        && (has_branch(destination, &branch) || has_remote_branch(destination, &branch))
    {
        return Ok(branch);
    }

    for candidate in FALLBACK_BRANCHES {
        if has_branch(destination, candidate) {
            return Ok((*candidate).to_owned());
        }
    }

    Err(format!(
        "cannot find the default branch: refs/remotes/origin/HEAD does not name one that exists, and there is no local {}",
        FALLBACK_BRANCHES.join(" or ")
    ))
}

/// The branch `origin` records as its default, if it records one.
fn origin_default(destination: &Path) -> Option<String> {
    let head = git::line(
        destination,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()?;

    head.strip_prefix("origin/").map(str::to_owned)
}

pub(super) fn has_branch(repository: &Path, branch: &str) -> bool {
    has_ref(repository, &format!("refs/heads/{branch}"))
}

fn has_remote_branch(repository: &Path, branch: &str) -> bool {
    has_ref(repository, &format!("refs/remotes/origin/{branch}"))
}

fn has_ref(repository: &Path, reference: &str) -> bool {
    git::output(repository, &["rev-parse", "--verify", "--quiet", reference]).is_ok()
}

/// Drops the branches, stashes and reflogs the copy inherited from the source.
///
/// A checkout that has been worked in holds branches for other tasks. Copying
/// them into a bay would present them as the bay's own work, so the copy keeps
/// only the branch it starts on. They remain in the source, which is recorded
/// as the `local` remote, so `git fetch local` restores any of them.
fn prune(destination: &Path, keep: &str) -> Result<(), String> {
    let refs = git::line(
        destination,
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    )?;

    let mut transaction = String::new();
    for reference in refs.lines() {
        if reference != format!("refs/heads/{keep}") {
            transaction.push_str("delete ");
            transaction.push_str(reference);
            transaction.push('\n');
        }
    }
    if !transaction.is_empty() {
        update_refs(destination, &transaction)?;
    }

    if has_ref(destination, "refs/stash") {
        update_refs(destination, "delete refs/stash\n")?;
    }

    run_hookless(destination, &["reflog", "expire", "--expire=now", "--all"])?;

    Ok(())
}

/// Applies a batch of ref updates in one transaction.
fn update_refs(destination: &Path, transaction: &str) -> Result<(), String> {
    let mut child = git::command(destination)
        .args(["-c", HOOKS_DISABLED, "update-ref", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| format!("running git: {source}"))?;

    child
        .stdin
        .take()
        .expect("stdin was piped")
        .write_all(transaction.as_bytes())
        .map_err(|source| format!("writing to git: {source}"))?;

    let output = child
        .wait_with_output()
        .map_err(|source| format!("waiting for git: {source}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(git::failure_reason(&output))
    }
}

/// Removes what the copy left behind inside the entries it copied.
///
/// One `-f` only. A second would also delete an untracked nested repository,
/// which is somebody's checkout rather than junk, so that is reported instead.
fn clean(destination: &Path) -> Result<(), String> {
    git::output(destination, &["clean", "-x", "-d", "-f"])?;
    Ok(())
}

/// Tidies inside submodules, which the parent's `clean` does not reach.
///
/// The command is a constant rather than anything from the repository, and
/// `foreach` is how git reaches submodules at any depth.
fn tidy_submodules(destination: &Path) -> Result<(), String> {
    run_hookless(
        destination,
        &[
            "submodule",
            "foreach",
            "--quiet",
            "--recursive",
            "git clean -x -d -f",
        ],
    )
}

/// Runs git in `destination` with the repository's hooks disabled.
///
/// The copy carries the source's hooks, and `switch`, `update-ref` and
/// `submodule foreach` all run them. A hook installed for the checkout the copy
/// came from can abort the copy, so every command in [`copy`] that can write
/// goes through here. The hooks stay in the copy and run normally once the
/// project is in use.
pub(super) fn run_hookless(destination: &Path, arguments: &[&str]) -> Result<(), String> {
    let output = git::command(destination)
        .args(["-c", HOOKS_DISABLED])
        .args(arguments)
        .output()
        .map_err(|source| format!("running git: {source}"))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(git::failure_reason(&output))
    }
}

/// The URL the copy's `origin` remote points at, when it has one.
fn origin_url(destination: &Path) -> Option<String> {
    git::line(destination, &["remote", "get-url", "origin"]).ok()
}

/// Records the checkout the project was copied from.
fn add_local_remote(destination: &Path, source: &Path) -> Result<(), String> {
    let output = git::command(destination)
        .args(["remote", "add", LOCAL_REMOTE])
        .arg(source)
        .output()
        .map_err(|source| format!("running git: {source}"))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(git::failure_reason(&output))
    }
}

/// Records the branches the source checkout held, so a project with no remote
/// of its own can still tell what is stored.
///
/// Such a project's only remote is `local`, and `bay` checks it like any other
/// remote, so the copy needs its references, and the source's default branch,
/// from the start. Nothing is fetched for a project that has a remote of its
/// own, because `bay` leaves `local` out of that project's answer and the
/// references would go unread.
///
/// Returns whether the copy has a remote other than `local`.
fn record_local_branches(destination: &Path) -> Result<bool, String> {
    let remotes = git::line(destination, &["remote"])?;
    if remotes
        .lines()
        .any(|name| !name.is_empty() && name != LOCAL_REMOTE)
    {
        return Ok(true);
    }

    // Both writes go through the same suppression as the rest of the copy, so
    // a hook the source carries cannot decide whether the project is added.
    run_hookless(
        destination,
        &["fetch", "--quiet", "--no-recurse-submodules", LOCAL_REMOTE],
    )?;

    // Git does not record a remote's default branch on every fetch, and an
    // older git never does, so it is asked for. A source whose `HEAD` is
    // detached has no default branch to record, which leaves the containment
    // test without a target rather than failing the copy.
    let _ = run_hookless(destination, &["remote", "set-head", LOCAL_REMOTE, "--auto"]);

    Ok(false)
}

/// Confirms the copy holds no changes, so a bay never starts with work in it
/// that came from somewhere else.
///
/// The flags are explicit because the copy carries the source's configuration,
/// where `status.showUntrackedFiles` could hide leftovers, and because
/// submodules are part of the project rather than something to ignore. Every
/// untracked entry is listed, so a repository nested inside an untracked
/// directory is named rather than the directory above it.
fn ensure_clean(destination: &Path) -> Result<(), String> {
    let output = git::output(
        destination,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;

    match first_change(destination, &output.stdout) {
        Some(change) => Err(format!("the copy is not clean: {change}")),
        None => Ok(()),
    }
}

/// The first change in a NUL-separated porcelain status, described for a
/// person, or `None` when the tree is clean.
fn first_change(destination: &Path, status: &[u8]) -> Option<String> {
    let entry = status
        .split(|byte| *byte == 0)
        .find(|entry| !entry.is_empty())?;
    let code = entry
        .get(..2)
        .and_then(|code| std::str::from_utf8(code).ok())
        .unwrap_or_default()
        .trim();
    // A path is kept as bytes: it is used to look at the file system, and a
    // lossy copy would point somewhere that does not exist.
    let path = entry.get(3..).unwrap_or_default();
    let path = path.strip_suffix(b"/").unwrap_or(path);
    let path = Path::new(OsStr::from_bytes(path));

    if path.as_os_str().is_empty() {
        return Some(format!("{code} ?"));
    }

    // A checkout git will not remove has a `.git` of its own, as a directory,
    // or as a file when it is a linked worktree.
    let git_dir = destination.join(path).join(".git");
    let nested = git::is_real_directory(&git_dir)
        || fs::symlink_metadata(&git_dir).is_ok_and(|metadata| metadata.is_file());

    if nested && code == "??" {
        return Some(format!(
            "{} is an untracked repository, which git will not remove; remove it from the source or ignore it",
            path.display()
        ));
    }

    // Cleaning inside a submodule cannot change which commit it is on, nor
    // remove a repository it holds.
    if nested {
        return Some(format!(
            "the submodule {} does not match the default branch, or holds something git will not clean; update or clean it in the source, then retry",
            path.display()
        ));
    }

    Some(format!("{code} {}", path.display()))
}
