//! Projects found in the configured project libraries.
//!
//! A project in a library is a checkout on this machine. Adding one by name
//! copies it into a bay rather than cloning it from its remote, so the copy
//! shares its file data with the original through the filesystem's
//! copy-on-write support and costs almost no disk.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::bay;
use crate::error::Error;
use crate::git;

/// Markers that mean a repository is in the middle of an operation.
///
/// A copy taken while git is rewriting a repository can miss objects or read
/// refs that are about to change, so adding one refuses rather than risk it.
const BUSY_MARKERS: &[&str] = &[
    "index.lock",
    "shallow.lock",
    "gc.pid",
    "rebase-merge",
    "rebase-apply",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
];

/// Branch names looked for when the repository records no default of its own.
const FALLBACK_BRANCHES: &[&str] = &["main", "master"];

/// The remote the copy is given, pointing at the checkout it came from.
///
/// It names another checkout on this machine rather than a server, so it is
/// left out of a project's answer when that project has a remote of its own.
pub(crate) const LOCAL_REMOTE: &str = "local";

/// Git configuration that finds no hooks, used while the copy is being made.
const HOOKS_DISABLED: &str = "core.hooksPath=/dev/null";

/// Copy options that clone file data rather than duplicate it where the
/// filesystem supports it.
///
/// Both fall back to a full copy by themselves, so a destination filesystem
/// without copy-on-write still gets a usable project, just at full cost.
#[cfg(target_os = "macos")]
const COPY_OPTIONS: &[&str] = &["-R", "-c"];
#[cfg(not(target_os = "macos"))]
const COPY_OPTIONS: &[&str] = &["-R", "--reflink=auto"];

/// A project's name, valid as a single directory name.
///
/// A name given on the command line is a directory name in one of the
/// configured libraries, never a path or a URL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Name(String);

impl Name {
    /// Validates a name given on the command line.
    pub fn parse(value: &str) -> Result<Self, Error> {
        if is_usable_directory_name(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(Error::InvalidProjectName {
                name: value.to_owned(),
            })
        }
    }

    /// The name as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A project found in the library.
#[derive(Debug)]
pub struct Project {
    /// The checkout's path, which is the library joined with the name.
    pub path: PathBuf,
    /// The project's name, which is the directory it occupies in a bay.
    pub name: String,
}

/// A project found in a library by a listing.
#[derive(Debug)]
pub struct Listed {
    /// The project's name, which is the directory it occupies in a bay.
    pub name: String,
    /// The checkout's path in the library.
    pub path: PathBuf,
    /// The earlier library's checkout with the same name, when one shadows it.
    pub shadowed_by: Option<PathBuf>,
}

/// The projects found across the configured libraries.
#[derive(Debug)]
pub struct Listing {
    /// Every project found, ordered by name and then by library order.
    pub projects: Vec<Listed>,
}

impl Listing {
    /// Renders the listing for a person, abbreviating paths below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        if self.projects.is_empty() {
            return "No projects in the configured project libraries".to_owned();
        }

        let width = self
            .projects
            .iter()
            .map(|project| project.name.chars().count())
            .chain(std::iter::once("Name".len()))
            .max()
            .unwrap_or("Name".len());

        let mut out = format!("  {:<width$}  Path\n", "Name");
        for project in &self.projects {
            let path = bay::abbreviate_home(&project.path, home.clone());
            out.push_str(&format!("  {:<width$}  {path}", project.name));
            if let Some(winner) = &project.shadowed_by {
                out.push_str(&format!(
                    " (shadowed by {})",
                    bay::abbreviate_home(winner, home.clone())
                ));
            }
            out.push('\n');
        }
        out.push('\n');

        let count = self.projects.len();
        let noun = if count == 1 { "project" } else { "projects" };
        out.push_str(&format!("{count} {noun}"));
        out
    }

    /// Renders the listing as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct ProjectView {
            name: String,
            path: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            shadowed_by: Option<String>,
        }

        #[derive(Serialize)]
        struct View {
            projects: Vec<ProjectView>,
        }

        let projects = self
            .projects
            .iter()
            .map(|project| ProjectView {
                name: project.name.clone(),
                path: project.path.to_string_lossy().into_owned(),
                shadowed_by: project
                    .shadowed_by
                    .as_ref()
                    .map(|winner| winner.to_string_lossy().into_owned()),
            })
            .collect();

        Ok(serde_json::to_string_pretty(&View { projects })?)
    }
}

/// Lists the projects in the configured libraries.
///
/// Only immediate children of each library are considered, and an entry counts
/// only when it passes the same checkout check `bay add` uses. Missing
/// libraries are skipped, while a library that exists but cannot be read is an
/// error. The same library path configured more than once is read once, at its
/// first position. Projects are ordered by name and then by the order of the
/// libraries, with a later checkout of the same name marked as shadowed by the
/// first.
pub fn list(libraries: &[PathBuf]) -> Result<Listing, Error> {
    let mut projects = Vec::new();
    let mut seen_libraries = BTreeSet::new();

    for library in libraries {
        if !seen_libraries.insert(library.as_path()) {
            continue;
        }

        let entries = match fs::read_dir(library) {
            Ok(entries) => entries,
            Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(Error::ReadProjectLibrary {
                    path: library.clone(),
                    source,
                });
            }
        };

        for entry in entries {
            let entry = entry.map_err(|source| Error::ReadProjectLibrary {
                path: library.clone(),
                source,
            })?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_usable_directory_name(&name) {
                continue;
            }

            let path = entry.path();
            if !git::is_real_directory(&path)
                || !git::is_real_directory(&path.join(".git"))
                || !git::is_checkout(&path)
            {
                continue;
            }

            projects.push(Listed {
                name,
                path,
                shadowed_by: None,
            });
        }
    }

    projects.sort_by(|left, right| left.name.cmp(&right.name));

    let mut winners: BTreeMap<String, PathBuf> = BTreeMap::new();
    for project in &mut projects {
        if let Some(winner) = winners.get(&project.name) {
            project.shadowed_by = Some(winner.clone());
        } else {
            winners.insert(project.name.clone(), project.path.clone());
        }
    }

    Ok(Listing { projects })
}

/// How a project ended up when updating the project libraries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateStatus {
    /// The local default branch moved forward to match the remote.
    Updated,
    /// The local default branch already matched the remote.
    UpToDate,
    /// The fetch succeeded, but the local default branch was left where it was.
    Fetched,
    /// The project has no `origin` remote to fetch from.
    Skipped,
    /// Fetching or updating the project failed.
    Failed,
}

impl UpdateStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Updated => "updated",
            Self::UpToDate => "up_to_date",
            Self::Fetched => "fetched",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

/// The result of updating one project in a library.
#[derive(Debug)]
pub struct ProjectUpdate {
    /// The project's name, which is the directory it occupies in a bay.
    pub name: String,
    /// The checkout's path in the library.
    pub path: PathBuf,
    /// The default branch the update looked at, when it could be determined.
    pub branch: Option<String>,
    /// What the update did for this project.
    pub status: UpdateStatus,
    /// Why the local default branch was not updated, or what failed.
    pub reason: Option<String>,
}

/// The results of updating every project in the selected libraries.
#[derive(Debug)]
pub struct UpdateReport {
    /// Every project found, in the order it was updated.
    pub projects: Vec<ProjectUpdate>,
}

impl ProjectUpdate {
    /// Renders the project's result as one line for a person.
    pub fn describe(&self) -> String {
        match self.status {
            UpdateStatus::Updated => format!(
                "✓ {} updated ({})",
                self.name,
                self.branch.as_deref().unwrap_or("default branch")
            ),
            UpdateStatus::UpToDate => format!(
                "✓ {} already up to date ({})",
                self.name,
                self.branch.as_deref().unwrap_or("default branch")
            ),
            UpdateStatus::Fetched => format!(
                "- {} fetched; {} not updated: {}",
                self.name,
                self.branch.as_deref().unwrap_or("the default branch"),
                self.reason.as_deref().unwrap_or("unknown reason")
            ),
            UpdateStatus::Skipped => format!(
                "- {} skipped: {}",
                self.name,
                self.reason.as_deref().unwrap_or("unknown reason")
            ),
            UpdateStatus::Failed => format!(
                "✗ {} failed: {}",
                self.name,
                self.reason.as_deref().unwrap_or("unknown reason")
            ),
        }
    }
}

impl UpdateReport {
    /// How many projects failed.
    pub fn failed_count(&self) -> usize {
        self.projects
            .iter()
            .filter(|project| project.status == UpdateStatus::Failed)
            .count()
    }

    /// Renders the report's summary for a person, or the empty-library notice.
    pub fn describe(&self) -> String {
        if self.projects.is_empty() {
            return "No projects in the configured project libraries".to_owned();
        }

        let counts = [
            (UpdateStatus::Updated, "updated"),
            (UpdateStatus::UpToDate, "up to date"),
            (UpdateStatus::Fetched, "fetched only"),
            (UpdateStatus::Skipped, "skipped"),
            (UpdateStatus::Failed, "failed"),
        ];
        let parts: Vec<String> = counts
            .iter()
            .filter_map(|(status, label)| {
                let count = self
                    .projects
                    .iter()
                    .filter(|project| project.status == *status)
                    .count();
                (count > 0).then(|| format!("{count} {label}"))
            })
            .collect();
        let count = self.projects.len();
        let noun = if count == 1 { "project" } else { "projects" };
        format!("{count} {noun}: {}", parts.join(", "))
    }

    /// Renders the update report as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct ProjectView<'a> {
            name: &'a str,
            path: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            branch: Option<&'a str>,
            status: &'static str,
            #[serde(skip_serializing_if = "Option::is_none")]
            reason: Option<&'a str>,
        }

        #[derive(Serialize)]
        struct View<'a> {
            projects: Vec<ProjectView<'a>>,
        }

        let projects = self
            .projects
            .iter()
            .map(|project| ProjectView {
                name: &project.name,
                path: project.path.to_string_lossy().into_owned(),
                branch: project.branch.as_deref(),
                status: project.status.as_str(),
                reason: project.reason.as_deref(),
            })
            .collect();

        Ok(serde_json::to_string_pretty(&View { projects })?)
    }
}

/// Fetches every project in the configured libraries and fast-forwards its
/// local default branch when that is safe.
///
/// Projects are discovered the way `bay projects` discovers them, ordered by
/// name and then library order, with shadowed checkouts included. Missing
/// libraries are skipped and an unreadable one is an error. Every project with
/// an `origin` is fetched before any branch is considered, because fetching
/// changes no working tree. A local default branch is then fast-forwarded when
/// it is not checked out, or when it is checked out, clean, and on that branch.
/// A checkout that is busy, dirty, ahead, or diverged keeps its branch and the
/// fetch stands.
pub fn update<F>(libraries: &[PathBuf], mut on_result: F) -> Result<UpdateReport, Error>
where
    F: FnMut(&ProjectUpdate),
{
    let listing = list(libraries)?;
    let mut projects = Vec::with_capacity(listing.projects.len());
    for discovered in &listing.projects {
        let result = update_project(&discovered.name, &discovered.path);
        on_result(&result);
        projects.push(result);
    }

    Ok(UpdateReport { projects })
}

/// Updates one project, reporting what happened instead of failing the run.
fn update_project(name: &str, path: &Path) -> ProjectUpdate {
    let mut update = ProjectUpdate {
        name: name.to_owned(),
        path: path.to_path_buf(),
        branch: None,
        status: UpdateStatus::Failed,
        reason: None,
    };

    let remotes = match git::line(path, &["remote"]) {
        Ok(remotes) => remotes,
        Err(reason) => {
            update.reason = Some(reason);
            return update;
        }
    };
    if !remotes.lines().any(|remote| remote == "origin") {
        update.status = UpdateStatus::Skipped;
        update.reason = Some("no origin remote".to_owned());
        return update;
    }

    if let Err(reason) = run_hookless(
        path,
        &["fetch", "--quiet", "--no-recurse-submodules", "origin"],
    ) {
        update.reason = Some(reason);
        return update;
    }

    let branch = match default_branch(path) {
        Ok(branch) => branch,
        Err(reason) => {
            update.reason = Some(reason);
            return update;
        }
    };
    update.branch = Some(branch.clone());

    let remote_ref = format!("refs/remotes/origin/{branch}");
    let remote_tip = match git::line(
        path,
        &["rev-parse", "--verify", "--quiet", remote_ref.as_str()],
    ) {
        Ok(tip) => tip,
        Err(_) => {
            update.status = UpdateStatus::Fetched;
            update.reason = Some(format!("origin has no {branch} branch"));
            return update;
        }
    };

    if !has_branch(path, &branch) {
        update.status = UpdateStatus::Fetched;
        update.reason = Some(format!("no local {branch} branch"));
        return update;
    }

    let branch_ref = format!("refs/heads/{branch}");
    let local_tip = match git::line(
        path,
        &["rev-parse", "--verify", "--quiet", branch_ref.as_str()],
    ) {
        Ok(tip) => tip,
        Err(reason) => {
            update.reason = Some(reason);
            return update;
        }
    };

    if local_tip == remote_tip {
        update.status = UpdateStatus::UpToDate;
        return update;
    }

    let local_is_ancestor = match is_ancestor(path, &local_tip, &remote_tip) {
        Ok(is_ancestor) => is_ancestor,
        Err(reason) => {
            update.reason = Some(reason);
            return update;
        }
    };
    if !local_is_ancestor {
        let remote_is_ancestor = match is_ancestor(path, &remote_tip, &local_tip) {
            Ok(is_ancestor) => is_ancestor,
            Err(reason) => {
                update.reason = Some(reason);
                return update;
            }
        };
        update.status = UpdateStatus::Fetched;
        update.reason = Some(if remote_is_ancestor {
            format!("local {branch} is ahead of origin/{branch}")
        } else {
            format!("local {branch} has diverged from origin/{branch}")
        });
        return update;
    }

    if let Some(marker) = busy_marker(path) {
        update.status = UpdateStatus::Fetched;
        update.reason = Some(format!(
            "the checkout is in the middle of an operation ({marker})"
        ));
        return update;
    }

    let head_branch = git::line(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
    if head_branch.as_deref() == Some(branch.as_str()) {
        match has_changes(path) {
            Ok(true) => {
                update.status = UpdateStatus::Fetched;
                update.reason = Some("the working tree has changes".to_owned());
                return update;
            }
            Ok(false) => {}
            Err(reason) => {
                update.reason = Some(reason);
                return update;
            }
        }

        match fast_forward_checked_out(path, &remote_ref) {
            Ok(FastForward::Updated) => {}
            Ok(FastForward::Skipped(reason)) => {
                update.status = UpdateStatus::Fetched;
                update.reason = Some(reason);
                return update;
            }
            Err(reason) => {
                update.reason = Some(reason);
                return update;
            }
        }
    } else {
        match checked_out_in_worktree(path, &branch) {
            Ok(true) => {
                update.status = UpdateStatus::Fetched;
                update.reason = Some(format!("{branch} is checked out in another worktree"));
                return update;
            }
            Ok(false) => {}
            Err(reason) => {
                update.reason = Some(reason);
                return update;
            }
        }

        if let Err(reason) = run_hookless(
            path,
            &[
                "update-ref",
                branch_ref.as_str(),
                remote_tip.as_str(),
                local_tip.as_str(),
            ],
        ) {
            update.reason = Some(reason);
            return update;
        }
    }

    update.status = UpdateStatus::Updated;
    update
}

/// Whether git reports `ancestor` as an ancestor of `descendant`.
fn is_ancestor(path: &Path, ancestor: &str, descendant: &str) -> Result<bool, String> {
    let output = git::command(path)
        .args(["merge-base", "--is-ancestor", ancestor, descendant])
        .output()
        .map_err(|source| format!("running git: {source}"))?;

    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git::failure_reason(&output)),
    }
}

/// Whether `branch` is checked out in any worktree of the repository.
///
/// A branch can only be moved by ref while it is not checked out. `update-ref`
/// would move the shared branch even when a linked worktree holds it, leaving
/// that worktree's index and files behind.
fn checked_out_in_worktree(path: &Path, branch: &str) -> Result<bool, String> {
    let listing = git::line(path, &["worktree", "list", "--porcelain"])?;
    let branch_line = format!("branch refs/heads/{branch}");

    Ok(listing.lines().any(|line| line == branch_line))
}

/// The marker in a checkout's git directory that says an operation is running.
fn busy_marker(path: &Path) -> Option<&'static str> {
    let git_dir = path.join(".git");
    BUSY_MARKERS
        .iter()
        .copied()
        .find(|marker| git_dir.join(marker).exists())
}

/// Whether the checkout has tracked changes, untracked files, or a changed
/// submodule.
fn has_changes(path: &Path) -> Result<bool, String> {
    let output = git::output(
        path,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?;

    Ok(!output.stdout.is_empty())
}

/// The result of attempting a fast-forward.
enum FastForward {
    Updated,
    Skipped(String),
}

/// Recognises Git's refusals for working-tree files its merge would overwrite.
///
/// Returns whether the refusal was about untracked or ignored files and the
/// first listed path, when there is one.
fn fast_forward_refusal(stderr: &str) -> Option<(bool, Option<&str>)> {
    const UNTRACKED: &str =
        "error: The following untracked working tree files would be overwritten by merge:";
    const DIRECTORIES: &str =
        "error: Updating the following directories would lose untracked files in them:";
    const LOCAL_CHANGES: &str =
        "error: Your local changes to the following files would be overwritten by merge:";

    let mut kind = None;
    let mut path = None;
    let mut listing_paths = false;
    for line in stderr.lines() {
        let refusal = match line {
            UNTRACKED | DIRECTORIES => Some(true),
            LOCAL_CHANGES => Some(false),
            _ => None,
        };
        if let Some(untracked) = refusal {
            kind = Some(untracked);
            listing_paths = true;
            continue;
        }
        if !listing_paths {
            continue;
        }
        let Some(candidate) = line.strip_prefix('\t') else {
            listing_paths = false;
            continue;
        };
        if path.is_none() && !candidate.is_empty() {
            path = Some(candidate);
        }
    }

    kind.map(|untracked| (untracked, path))
}

/// Fast-forwards the branch that is checked out to `remote_ref`.
///
/// The branch is already known to be an ancestor of the remote reference and
/// the working tree to have no tracked changes. Hooks are disabled and
/// submodule recursion is left off, as it is for the copy `bay add` makes.
fn fast_forward_checked_out(path: &Path, remote_ref: &str) -> Result<FastForward, String> {
    let output = git::command(path)
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .args([
            "-c",
            HOOKS_DISABLED,
            "-c",
            "submodule.recurse=false",
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            "--no-edit",
            "--quiet",
            remote_ref,
        ])
        .output()
        .map_err(|source| format!("running git: {source}"))?;

    if output.status.success() {
        return Ok(FastForward::Updated);
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.code() == Some(1)
        && let Some((untracked, path)) = fast_forward_refusal(&stderr)
    {
        let reason = match (untracked, path) {
            (true, Some(path)) => {
                format!("ignored or untracked files would be overwritten: {path}")
            }
            (true, None) => "ignored or untracked files would be overwritten".to_owned(),
            (false, Some(path)) => format!("the working tree has changes: {path}"),
            (false, None) => "the working tree has changes".to_owned(),
        };
        return Ok(FastForward::Skipped(reason));
    }

    Err(git::failure_reason(&output))
}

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

/// What the copy has where its work can be stored.
#[derive(Debug)]
pub(crate) struct Copied {
    /// The URL the copy's `origin` remote points at, when it has one.
    pub origin: Option<String>,
    /// Whether the copy has a remote other than the `local` one.
    pub has_remote: bool,
}

/// Whether a value can be a project's directory name.
pub(crate) fn is_usable_directory_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|character| matches!(character, '/' | '\\'))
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
fn default_branch(destination: &Path) -> Result<String, String> {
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

fn has_branch(repository: &Path, branch: &str) -> bool {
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
fn run_hookless(destination: &Path, arguments: &[&str]) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn name(value: &str) -> Name {
        Name::parse(value).expect("a valid project name")
    }

    fn write_config(directory: &Path) -> PathBuf {
        directory.join("config.toml")
    }

    #[test]
    fn accepts_names_that_are_a_single_directory() {
        for value in ["repo", "daily-note-calendar", "my.repo", "a_b"] {
            assert_eq!(name(value).as_str(), value);
        }
    }

    #[test]
    fn rejects_names_that_are_paths_or_hidden() {
        for value in ["", ".", "..", ".git", "owner/repo", "../repo", "a\\b"] {
            assert!(
                matches!(Name::parse(value), Err(Error::InvalidProjectName { name }) if name == value),
                "accepted {value:?}"
            );
        }
    }

    #[test]
    fn an_empty_library_is_reported_as_such() {
        let directory = TempDir::new().expect("temp dir");
        let config_path = write_config(directory.path());

        let error = find(&[], &name("repo"), &config_path).expect_err("fails");

        assert!(matches!(
            error,
            Error::ProjectLibraryEmpty { name, path }
                if name == "repo" && path == config_path
        ));
    }

    #[test]
    fn a_missing_project_names_the_libraries_searched() {
        let directory = TempDir::new().expect("temp dir");
        let first = directory.path().join("first");
        let second = directory.path().join("second");
        fs::create_dir_all(&first).expect("creates the library");
        fs::create_dir_all(&second).expect("creates the library");

        let error = find(
            &[first.clone(), second.clone()],
            &name("repo"),
            &write_config(directory.path()),
        )
        .expect_err("fails");

        assert!(matches!(
            error,
            Error::ProjectNotFound { name, searched }
                if name == "repo"
                    && searched == format!("{}, {}", first.display(), second.display())
        ));
    }

    #[test]
    fn a_plain_directory_is_not_a_project() {
        let directory = TempDir::new().expect("temp dir");
        let library = directory.path().join("library");
        fs::create_dir_all(library.join("repo")).expect("creates the directory");

        let error =
            find(&[library], &name("repo"), &write_config(directory.path())).expect_err("fails");

        assert!(matches!(error, Error::ProjectNotFound { .. }));
    }

    #[test]
    fn an_empty_listing_says_there_are_no_projects() {
        let listing = Listing {
            projects: Vec::new(),
        };

        assert_eq!(
            listing.describe(None),
            "No projects in the configured project libraries"
        );
        assert_eq!(
            listing.to_json().expect("renders"),
            "{\n  \"projects\": []\n}"
        );
    }

    #[test]
    fn a_listing_marks_only_the_shadowed_project_and_abbreviates_paths() {
        let home = Some(OsString::from("/home/woba"));
        let listing = Listing {
            projects: vec![
                Listed {
                    name: "alpha".to_owned(),
                    path: PathBuf::from("/home/woba/first/alpha"),
                    shadowed_by: None,
                },
                Listed {
                    name: "alpha".to_owned(),
                    path: PathBuf::from("/home/woba/second/alpha"),
                    shadowed_by: Some(PathBuf::from("/home/woba/first/alpha")),
                },
            ],
        };

        assert_eq!(
            listing.describe(home),
            "  Name   Path\n  alpha  ~/first/alpha\n  alpha  ~/second/alpha (shadowed by ~/first/alpha)\n\n2 projects"
        );

        let value: serde_json::Value =
            serde_json::from_str(&listing.to_json().expect("renders")).expect("parses");
        assert_eq!(
            value,
            serde_json::json!({
                "projects": [
                    {
                        "name": "alpha",
                        "path": "/home/woba/first/alpha",
                    },
                    {
                        "name": "alpha",
                        "path": "/home/woba/second/alpha",
                        "shadowed_by": "/home/woba/first/alpha",
                    },
                ],
            })
        );
    }

    #[test]
    fn fast_forward_refusals_are_recognised_by_header_and_keep_path_spacing() {
        assert_eq!(
            fast_forward_refusal(
                "error: The following untracked working tree files would be overwritten by merge:\n\t  spaced name  \nPlease move or remove them before you merge.\nAborting\n"
            ),
            Some((true, Some("  spaced name  ")))
        );
        assert_eq!(
            fast_forward_refusal(
                "error: Updating the following directories would lose untracked files in them:\n\tbuild\n\nAborting\n"
            ),
            Some((true, Some("build")))
        );
        assert_eq!(
            fast_forward_refusal(
                "error: Your local changes to the following files would be overwritten by merge:\n\tfile.txt\nPlease commit your changes or stash them before you merge.\nAborting\n"
            ),
            Some((false, Some("file.txt")))
        );
        assert_eq!(
            fast_forward_refusal(
                "fatal: something mentioning untracked working tree files\n\tfile\n"
            ),
            None
        );
    }

    #[test]
    fn listing_ignores_missing_libraries_and_reports_unreadable_ones() {
        let directory = TempDir::new().expect("temp dir");
        let missing = directory.path().join("missing");

        let listing = list(&[missing]).expect("missing libraries are skipped");
        assert!(listing.projects.is_empty());

        let file = directory.path().join("not-a-directory");
        fs::write(&file, "not a library\n").expect("writes the file");
        let error = list(std::slice::from_ref(&file)).expect_err("a file cannot be a library");
        assert!(matches!(
            error,
            Error::ReadProjectLibrary { path, .. } if path == file
        ));
    }
}
