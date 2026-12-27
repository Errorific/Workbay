use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::Error;
use crate::git;

use super::checkout::{default_branch, has_branch, run_hookless};
use super::{HOOKS_DISABLED, busy_marker, list};

mod pool;
use pool::collect_updates;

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

/// Limits on how a library update runs.
#[derive(Clone, Copy, Debug)]
pub struct UpdateOptions {
    /// How many projects to update at once.
    pub threads: usize,
    /// How many failed projects trigger stopping fresh starts.
    pub failure_threshold: usize,
    /// Whether to keep starting projects after the failure threshold.
    pub continue_on_failure: bool,
}

/// The results of updating every touched project in the selected libraries.
#[derive(Debug)]
pub struct UpdateReport {
    /// Every touched project, in discovery order.
    pub projects: Vec<ProjectUpdate>,
    /// Whether the run stopped starting projects before all were attempted.
    pub aborted: bool,
    /// How many discovered projects were never started.
    pub not_attempted: usize,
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
        struct FailedProjectView<'a> {
            name: &'a str,
            path: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            reason: Option<&'a str>,
        }

        #[derive(Serialize)]
        struct View<'a> {
            projects: Vec<ProjectView<'a>>,
            failed_count: usize,
            failed_projects: Vec<FailedProjectView<'a>>,
            aborted: bool,
            not_attempted: usize,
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

        let failed_projects: Vec<FailedProjectView<'_>> = self
            .projects
            .iter()
            .filter(|project| project.status == UpdateStatus::Failed)
            .map(|project| FailedProjectView {
                name: &project.name,
                path: project.path.to_string_lossy().into_owned(),
                reason: project.reason.as_deref(),
            })
            .collect();

        let view = View {
            projects,
            failed_count: failed_projects.len(),
            failed_projects,
            aborted: self.aborted,
            not_attempted: self.not_attempted,
        };

        Ok(serde_json::to_string_pretty(&view)?)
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
///
/// Up to `options.threads` projects are updated at once. `on_result` is called
/// on the calling thread as each project finishes. Once the cumulative failure
/// count reaches `options.failure_threshold`, no fresh projects start unless
/// `options.continue_on_failure` is set; in-flight projects finish and report.
pub fn update<F>(
    libraries: &[PathBuf],
    options: UpdateOptions,
    mut on_result: F,
) -> Result<UpdateReport, Error>
where
    F: FnMut(&ProjectUpdate),
{
    let listing = list(libraries)?;
    let discovered = listing.projects;
    if discovered.is_empty() {
        return Ok(UpdateReport {
            projects: Vec::new(),
            aborted: false,
            not_attempted: 0,
        });
    }

    let outcome = collect_updates(&discovered, options, &mut on_result);
    let not_attempted = outcome
        .results
        .iter()
        .filter(|result| result.is_none())
        .count();
    let projects = outcome.results.into_iter().flatten().collect();

    Ok(UpdateReport {
        projects,
        aborted: outcome.stopped && not_attempted > 0,
        not_attempted,
    })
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

    let branch = match fetch_origin_branch(path) {
        Ok(Some(branch)) => branch,
        Ok(None) => {
            update.status = UpdateStatus::Skipped;
            update.reason = Some("no origin remote".to_owned());
            return update;
        }
        Err(reason) => {
            update.reason = Some(reason);
            return update;
        }
    };
    update.branch = Some(branch.clone());

    match update_branch(path, &branch) {
        Ok(BranchOutcome::Updated) => update.status = UpdateStatus::Updated,
        Ok(BranchOutcome::UpToDate) => update.status = UpdateStatus::UpToDate,
        Ok(BranchOutcome::Fetched(reason)) => {
            update.status = UpdateStatus::Fetched;
            update.reason = Some(reason);
        }
        Err(reason) => update.reason = Some(reason),
    }
    update
}

/// Fetches `origin` and returns its default branch, or `None` when the
/// repository has no `origin` remote.
fn fetch_origin_branch(path: &Path) -> Result<Option<String>, String> {
    let remotes = git::line(path, &["remote"])?;
    if !remotes.lines().any(|remote| remote == "origin") {
        return Ok(None);
    }

    run_hookless(
        path,
        &["fetch", "--quiet", "--no-recurse-submodules", "origin"],
    )?;
    default_branch(path).map(Some)
}

/// What happened when comparing the local default branch with its remote.
enum BranchOutcome {
    Updated,
    UpToDate,
    Fetched(String),
}

/// Updates the local default branch from `origin` when that is safe.
fn update_branch(path: &Path, branch: &str) -> Result<BranchOutcome, String> {
    let remote_ref = format!("refs/remotes/origin/{branch}");
    let remote_tip = match git::line(
        path,
        &["rev-parse", "--verify", "--quiet", remote_ref.as_str()],
    ) {
        Ok(tip) => tip,
        Err(_) => {
            return Ok(BranchOutcome::Fetched(format!(
                "origin has no {branch} branch"
            )));
        }
    };

    if !has_branch(path, branch) {
        return Ok(BranchOutcome::Fetched(format!("no local {branch} branch")));
    }

    let branch_ref = format!("refs/heads/{branch}");
    let local_tip = git::line(
        path,
        &["rev-parse", "--verify", "--quiet", branch_ref.as_str()],
    )?;

    if local_tip == remote_tip {
        return Ok(BranchOutcome::UpToDate);
    }

    if !is_ancestor(path, &local_tip, &remote_tip)? {
        let reason = if is_ancestor(path, &remote_tip, &local_tip)? {
            format!("local {branch} is ahead of origin/{branch}")
        } else {
            format!("local {branch} has diverged from origin/{branch}")
        };
        return Ok(BranchOutcome::Fetched(reason));
    }

    fast_forward_branch(
        path,
        branch,
        &remote_ref,
        &branch_ref,
        &local_tip,
        &remote_tip,
    )
}

/// Fast-forwards a branch already known to be an ancestor of `remote_tip`.
fn fast_forward_branch(
    path: &Path,
    branch: &str,
    remote_ref: &str,
    branch_ref: &str,
    local_tip: &str,
    remote_tip: &str,
) -> Result<BranchOutcome, String> {
    if let Some(marker) = busy_marker(path) {
        return Ok(BranchOutcome::Fetched(format!(
            "the checkout is in the middle of an operation ({marker})"
        )));
    }

    let head_branch = git::line(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
    if head_branch.as_deref() == Some(branch) {
        if has_changes(path)? {
            return Ok(BranchOutcome::Fetched(
                "the working tree has changes".to_owned(),
            ));
        }

        return match fast_forward_checked_out(path, remote_ref)? {
            FastForward::Updated => Ok(BranchOutcome::Updated),
            FastForward::Skipped(reason) => Ok(BranchOutcome::Fetched(reason)),
        };
    }

    if checked_out_in_worktree(path, branch)? {
        return Ok(BranchOutcome::Fetched(format!(
            "{branch} is checked out in another worktree"
        )));
    }

    run_hookless(path, &["update-ref", branch_ref, remote_tip, local_tip])?;
    Ok(BranchOutcome::Updated)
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
pub(super) fn fast_forward_refusal(stderr: &str) -> Option<(bool, Option<&str>)> {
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
