//! Inspecting the projects in a bay for work that exists nowhere else.
//!
//! A project is a directory in a bay holding a git checkout of its own, so the
//! answer comes from the disk rather than from the manifest. `bay status`
//! reports it and `bay close` refuses on it, so both ask this module and they
//! cannot disagree.
//!
//! Nothing here reaches the network. A branch counts as stored when its commits
//! are on a remote reference this bay already knows about, which is what the
//! bay last fetched rather than what the remote holds now. A merge that landed
//! since then therefore leaves the branch reported, which is the direction that
//! costs a `--force` rather than the work.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Serialize, ser::Serializer};

use crate::error::Error;
use crate::git;
use crate::library::LOCAL_REMOTE;

/// How many changes a project lists before it stops naming them.
const MAX_LISTED_CHANGES: usize = 10;

/// Whether a project, or a whole bay, holds work that exists nowhere else.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    /// Nothing in it exists only here.
    Clean,
    /// Something in it exists only here.
    Dirty,
}

impl Status {
    /// The word `bay` reports the status as, in text and in JSON.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Dirty => "dirty",
        }
    }
}

impl Serialize for Status {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One project in a bay, as `bay status` reports it.
///
/// The findings are a change, a stash, a branch, a detached `HEAD`, and a
/// project git could not read. The verdict also needs somewhere the work could
/// be stored, which is what `remotes` says. `status` is derived from both
/// rather than stored, so they cannot drift apart, and an empty finding carries
/// no meaning beyond nothing found.
#[derive(Debug)]
pub struct Project {
    /// The project's name, which is the name of its directory in the bay.
    pub name: String,
    /// The project's directory.
    pub path: PathBuf,
    /// The URL the project's `origin` remote points at, when it has one.
    pub url: Option<String>,
    /// Every remote the project has, in name order, which is where its work can
    /// be stored. Without one, nothing in the project can be stored anywhere
    /// else, so it is reported once instead of branch by branch.
    pub remotes: Vec<String>,
    /// Tracked changes and untracked files, leaving out what git ignores.
    pub changes: Vec<Change>,
    /// Stash entries, newest first, which is git's order.
    pub stashes: Vec<Stash>,
    /// Local branches whose commits are on no remote.
    pub branches: Vec<Branch>,
    /// `HEAD`, when it is on no branch and at a commit no remote holds.
    pub detached: Option<Detached>,
    /// Why the project could not be inspected, when it could not be.
    pub unreadable: Option<String>,
}

impl Project {
    /// Whether the project holds nothing that exists only here.
    pub fn is_clean(&self) -> bool {
        self.unreadable.is_none()
            && !self.remotes.is_empty()
            && self.changes.is_empty()
            && self.stashes.is_empty()
            && self.branches.is_empty()
            && self.detached.is_none()
    }

    /// Whether the only remote is the checkout the project was copied from.
    ///
    /// Its work is stored on this machine and nowhere else, so `bay` says so
    /// even when the checks pass.
    pub fn is_local_only(&self) -> bool {
        self.remotes.len() == 1 && self.remotes[0] == LOCAL_REMOTE
    }

    /// The project's status, derived from what it holds.
    pub fn status(&self) -> Status {
        if self.is_clean() {
            Status::Clean
        } else {
            Status::Dirty
        }
    }

    /// What the project holds that exists nowhere else, as a clause that
    /// follows its name, or `None` when it holds nothing.
    pub fn summary(&self) -> Option<String> {
        if let Some(reason) = &self.unreadable {
            return Some(format!("cannot be inspected: {reason}"));
        }

        let mut parts = Vec::new();
        if self.remotes.is_empty() {
            parts.push("no remote to push to, so nothing in it is stored anywhere else".to_owned());
        }
        if !self.changes.is_empty() {
            parts.push(plural(
                self.changes.len(),
                "uncommitted change",
                "uncommitted changes",
            ));
        }
        if !self.stashes.is_empty() {
            parts.push(plural(self.stashes.len(), "stash", "stashes"));
        }
        if !self.branches.is_empty() {
            parts.push(plural(
                self.branches.len(),
                "branch with commits on no remote",
                "branches with commits on no remote",
            ));
        }
        if self.detached.is_some() {
            parts.push("a detached HEAD at a commit on no remote".to_owned());
        }

        if parts.is_empty() {
            None
        } else {
            Some(format!("has {}", parts.join(", ")))
        }
    }

    /// Renders the project for a person: its verdict, then what it holds.
    pub fn describe(&self) -> String {
        let mut out = format!("{}: {}", self.name, self.status().as_str());

        // A project that could not be read reports only why: the rest of the
        // picture is unknown rather than empty.
        if let Some(reason) = &self.unreadable {
            out.push_str(&format!("\n  cannot be inspected: {reason}"));
            return out;
        }

        if self.remotes.is_empty() {
            out.push_str("\n  no remote to push to, so nothing in it is stored anywhere else");
        }

        for change in self.changes.iter().take(MAX_LISTED_CHANGES) {
            out.push_str(&format!("\n  {} {}", change.code, change.path));
        }
        if self.changes.len() > MAX_LISTED_CHANGES {
            out.push_str(&format!(
                "\n  ... and {} more",
                self.changes.len() - MAX_LISTED_CHANGES
            ));
        }

        for stash in &self.stashes {
            out.push_str(&format!("\n  stash {}: {}", stash.reference, stash.message));
        }

        for branch in &self.branches {
            out.push_str(&format!(
                "\n  branch {}: {}",
                branch.name,
                plural(
                    branch.commits_on_no_remote,
                    "commit on no remote",
                    "commits on no remote"
                )
            ));
        }

        if let Some(detached) = &self.detached {
            out.push_str(&format!("\n  detached HEAD at {}", detached.commit));
        }

        out
    }
}

impl Serialize for Project {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            path: String,
            url: &'a Option<String>,
            remotes: &'a [String],
            status: Status,
            changes: &'a [Change],
            stashes: &'a [Stash],
            branches: &'a [Branch],
            detached: &'a Option<Detached>,
            unreadable: &'a Option<String>,
        }

        View {
            name: &self.name,
            path: self.path.to_string_lossy().into_owned(),
            url: &self.url,
            remotes: &self.remotes,
            status: self.status(),
            changes: &self.changes,
            stashes: &self.stashes,
            branches: &self.branches,
            detached: &self.detached,
            unreadable: &self.unreadable,
        }
        .serialize(serializer)
    }
}

/// A tracked change or an untracked file in a project.
#[derive(Debug, Serialize)]
pub struct Change {
    /// The code git gives the change, such as `M` or `??`.
    pub code: String,
    /// The path, relative to the project.
    pub path: String,
}

/// A stash entry, which is work git holds only in this checkout.
#[derive(Debug, Serialize)]
pub struct Stash {
    /// The reference git prints for the entry, such as `stash@{0}`.
    ///
    /// It names the entry's position in the reflog, so it renumbers as entries
    /// are added and dropped. `commit` is what identifies the entry.
    pub reference: String,
    /// The stash commit, which is the entry itself wherever the reflog has
    /// moved it to.
    pub commit: String,
    /// Git's description of the entry, such as `WIP on main: 1a2b3c4 notes`.
    pub message: String,
}

/// A local branch whose commits are on no remote.
#[derive(Debug, Serialize)]
pub struct Branch {
    /// The branch's name, which is the short form a person types.
    pub name: String,
    /// How many of its commits no remote reference holds.
    pub commits_on_no_remote: usize,
}

/// A `HEAD` that is on no branch.
#[derive(Debug, Serialize)]
pub struct Detached {
    /// The commit `HEAD` is at.
    pub commit: String,
}

/// Every project in the bay: its immediate children that hold a checkout of
/// their own, ordered by name.
///
/// Only immediate children are inspected, because that is where `bay add` puts
/// a project. A repository deeper in the bay is either part of one of these,
/// where that project's own status reports it, or somewhere `bay` did not put
/// it.
pub(crate) fn bay(path: &Path) -> Result<Vec<Project>, Error> {
    let entries = fs::read_dir(path).map_err(|source| Error::ReadBay {
        path: path.to_path_buf(),
        source,
    })?;

    let mut projects = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| Error::ReadBay {
            path: path.to_path_buf(),
            source,
        })?;
        let child = entry.path();

        // A project is a real directory. A link could point at a checkout
        // outside the bay, which is not this bay's work to report.
        if !fs::symlink_metadata(&child).is_ok_and(|metadata| metadata.is_dir()) {
            continue;
        }
        // Anything without a git directory of some kind is not a project yet.
        if fs::symlink_metadata(child.join(".git")).is_err() {
            continue;
        }

        projects.push(project(child));
    }

    projects.sort_by(|left, right| left.name.cmp(&right.name));

    Ok(projects)
}

/// One project, inspected.
///
/// A project that cannot be inspected is reported as unreadable rather than as
/// an error, so one broken project does not stop the rest of a bay from being
/// reported, and an unreadable project never reads as clean.
pub(crate) fn project(path: PathBuf) -> Project {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut project = Project {
        name,
        path,
        url: None,
        remotes: Vec::new(),
        changes: Vec::new(),
        stashes: Vec::new(),
        branches: Vec::new(),
        detached: None,
        unreadable: None,
    };

    if !git::is_checkout(&project.path) {
        project.unreadable = Some(
            "its git directory is not a directory inside it, so it is a linked worktree, a submodule, or git cannot read it"
                .to_owned(),
        );
        return project;
    }

    if let Err(reason) = inspect(&mut project) {
        // Part of the picture is not evidence of a clean project, so nothing
        // found before the failure is reported alongside it. The remote URL is
        // the exception: it is what the project was added from, which does not
        // depend on what git said afterwards.
        project.remotes.clear();
        project.changes.clear();
        project.stashes.clear();
        project.branches.clear();
        project.detached = None;
        project.unreadable = Some(reason);
    }

    project
}

/// Fills in what a confirmed checkout holds, or why it could not be read.
fn inspect(project: &mut Project) -> Result<(), String> {
    // The remote is read first so a project that fails later still reports
    // where it came from.
    project.url = git::line(&project.path, &["remote", "get-url", "origin"]).ok();
    project.remotes = remotes(&project.path)?;
    project.changes = changes(&project.path)?;
    project.stashes = stashes(&project.path)?;

    // Without a remote there is nothing a branch could be stored on, so the
    // project is reported once rather than branch by branch with each one's
    // whole history.
    if !project.remotes.is_empty() {
        let exclude_local = project.remotes.iter().any(|remote| remote != LOCAL_REMOTE);
        let target = remote_default_branch(&project.path, &project.remotes);
        project.branches = branches(&project.path, exclude_local, target.as_deref())?;
        project.detached = detached(&project.path, exclude_local)?;
    }

    Ok(())
}

/// Every remote the project has, in name order.
fn remotes(project: &Path) -> Result<Vec<String>, String> {
    let listing = git::line(project, &["remote"])?;
    let mut remotes: Vec<String> = listing
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    remotes.sort();

    Ok(remotes)
}

/// Tracked changes and untracked files, leaving out what git ignores.
///
/// The flags are explicit because the project's own configuration must not
/// change what is reported: `status.showUntrackedFiles` could hide a file, and
/// ignoring submodules would hide one that sits on another commit. Renames are
/// turned off so every record is one change and one path, whichever way git
/// would have paired them.
fn changes(project: &Path) -> Result<Vec<Change>, String> {
    let output = git::output(
        project,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--ignore-submodules=none",
            "--no-renames",
        ],
    )?;

    let mut changes: Vec<Change> = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| record.len() >= 4)
        .map(|record| Change {
            code: String::from_utf8_lossy(&record[..2]).trim().to_owned(),
            path: String::from_utf8_lossy(&record[3..]).into_owned(),
        })
        .collect();

    // Git reports tracked changes before untracked ones, which is its choice
    // rather than ours, so the report orders them itself.
    changes.sort_by(|left, right| left.path.cmp(&right.path));

    Ok(changes)
}

/// Every stash entry, newest first, which is the order `git stash list`
/// reports.
///
/// A stash entry is reachable only from the reflog of `refs/stash`, which
/// nothing fetches or pushes, so every entry is work that exists only here.
/// Whether its content also landed somewhere else is not asked: a stash is a
/// deliberate local save, and the containment test a branch gets would report a
/// stash whose change was committed and pushed as stored.
fn stashes(project: &Path) -> Result<Vec<Stash>, String> {
    // Signature verification is turned off because the project's configuration
    // would otherwise put the result of verifying a signed stash on the same
    // output. The reference, commit and message are passed as fields rather
    // than composed into one, so a message holding any punctuation still
    // separates cleanly.
    let listing = git::line(
        project,
        &[
            "stash",
            "list",
            "--no-show-signature",
            "--format=%gd%x00%H%x00%gs",
        ],
    )?;

    parse_stashes(&listing)
}

/// Reads the output of `git stash list` as stash entries.
///
/// An entry is one line holding the reference, the commit and the message
/// separated by NULs. A line carrying no separator at all is not an entry and
/// is left out: git writes signature verification to the same output when the
/// project's configuration asks for it, and such a line must not cost the
/// entries around it. A line that does carry the separator but not the three
/// fields is output bay does not understand, and it fails the read rather than
/// being dropped, because dropping it could report a stash as absent. Git
/// stores a stash message as a single reflog line, so an entry never straddles
/// two lines.
fn parse_stashes(listing: &str) -> Result<Vec<Stash>, String> {
    let mut stashes = Vec::new();

    for line in listing.lines() {
        if !line.contains('\0') {
            continue;
        }

        let fields: Vec<&str> = line.split('\0').collect();
        match fields.as_slice() {
            [reference, commit, message] => stashes.push(Stash {
                reference: (*reference).to_owned(),
                commit: (*commit).to_owned(),
                message: (*message).to_owned(),
            }),
            _ => {
                return Err(format!(
                    "git stash list reported an entry bay cannot read: {line}"
                ));
            }
        }
    }

    Ok(stashes)
}

/// Local branches whose commits no remote holds.
///
/// A branch is left out when its commits are on a remote reference, and when
/// its content is already in the remote's default branch, which is the state a
/// squash merge leaves behind.
///
/// `exclude_local` leaves the `local` remote's references out of the first
/// test, and `target` is the default branch the second one compares against.
fn branches(
    project: &Path,
    exclude_local: bool,
    target: Option<&str>,
) -> Result<Vec<Branch>, String> {
    // The full reference is carried through to git, because a short name can be
    // shadowed by a tag of the same name. The displayed name is derived from it
    // rather than asked for, because git lengthens a short name that would be
    // ambiguous.
    let listing = git::line(
        project,
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    )?;
    let mut branches = Vec::new();

    for reference in listing.lines().filter(|line| !line.is_empty()) {
        let Some(name) = reference.strip_prefix("refs/heads/") else {
            return Err(format!(
                "git for-each-ref reported a reference bay cannot read: {reference}"
            ));
        };

        let commits = commits_on_no_remote(project, reference, exclude_local)?;
        if commits == 0 {
            continue;
        }
        if target.is_some_and(|target| contains(project, target, reference)) {
            continue;
        }

        branches.push(Branch {
            name: name.to_owned(),
            commits_on_no_remote: commits,
        });
    }

    Ok(branches)
}

/// The remote branch a branch has to be contained in to count as stored: the
/// default branch of the remote the project's work is stored on, as this bay
/// last fetched it.
///
/// The full reference is returned, because a short name such as `origin/main`
/// can be shadowed by a tag of the same name. Anything that is not a
/// remote-tracking reference is refused rather than merged against, so a
/// damaged or hand-edited symbolic link cannot make a local branch stand in
/// for the remote.
fn remote_default_branch(project: &Path, remotes: &[String]) -> Option<String> {
    let remote = storage_remote(remotes)?;
    let target = git::line(
        project,
        &[
            "symbolic-ref",
            "--quiet",
            &format!("refs/remotes/{remote}/HEAD"),
        ],
    )
    .ok()?;

    target.starts_with("refs/remotes/").then_some(target)
}

/// The remote whose default branch a branch has to be contained in.
///
/// `origin` is the remote a project is cloned from, so it comes first. Without
/// one, the first remote that is not a checkout on this machine is used,
/// because that is the one anywhere else. A project whose only remote is a
/// checkout here uses it, since it is all the project has.
fn storage_remote(remotes: &[String]) -> Option<&str> {
    remotes
        .iter()
        .find(|name| name.as_str() == "origin")
        .or_else(|| remotes.iter().find(|name| name.as_str() != LOCAL_REMOTE))
        .or_else(|| remotes.first())
        .map(String::as_str)
}

/// Whether `branch` adds nothing to `target`, so every change it holds is
/// already there.
///
/// Git merges the two in memory and writes the result as a tree, without
/// touching the index, the working tree, or any reference. The result is the
/// target's own tree exactly when the branch adds nothing to it, which is what
/// a squash merge leaves behind. The objects git writes on the way are
/// unreferenced and collected later.
///
/// Anything git cannot answer, including a conflict or a git too old for
/// `--write-tree`, answers no: an undetected merge costs a `--force`, and an
/// assumed one costs the work.
fn contains(project: &Path, target: &str, branch: &str) -> bool {
    let Ok(tree) = git::line(
        project,
        &["rev-parse", "--verify", &format!("{target}^{{tree}}")],
    ) else {
        return false;
    };
    let Ok(merged) = git::output(project, &["merge-tree", "--write-tree", target, branch]) else {
        return false;
    };

    String::from_utf8_lossy(&merged.stdout)
        .lines()
        .next()
        .is_some_and(|line| line.trim() == tree)
}

/// How many commits `reference` holds that no remote holds.
///
/// The `local` remote is left out when the project has another one. `bay add`
/// points it at the checkout a project was copied from, so it names whatever
/// another checkout on this machine holds rather than anything a server does.
/// When it is the project's only remote it is not left out, because it is then
/// the one place the project's work can be stored.
fn commits_on_no_remote(
    project: &Path,
    reference: &str,
    exclude_local: bool,
) -> Result<usize, String> {
    let excluded = format!("--exclude={LOCAL_REMOTE}/*");
    let mut arguments: Vec<&str> = vec!["rev-list", "--count", reference, "--not"];
    if exclude_local {
        arguments.push(&excluded);
    }
    arguments.push("--remotes");

    let count = git::line(project, &arguments)?;

    count
        .trim()
        .parse()
        .map_err(|_| format!("git rev-list reported a commit count that bay cannot read: {count}"))
}

/// `HEAD`, when it is on no branch and at a commit no remote holds.
fn detached(project: &Path, exclude_local: bool) -> Result<Option<Detached>, String> {
    if git::line(project, &["symbolic-ref", "--quiet", "--short", "HEAD"]).is_ok() {
        return Ok(None);
    }

    // A repository with no commits has no commit to be detached at.
    let Ok(commits) = commits_on_no_remote(project, "HEAD", exclude_local) else {
        return Ok(None);
    };
    if commits == 0 {
        return Ok(None);
    }

    Ok(Some(Detached {
        commit: git::line(project, &["rev-parse", "HEAD"])?,
    }))
}

/// `number` with the noun that agrees with it.
fn plural(number: usize, singular: &str, plural: &str) -> String {
    if number == 1 {
        format!("{number} {singular}")
    } else {
        format!("{number} {plural}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_stashes_reads_every_entry() {
        // Two entries as git reports them, newest first. The messages are
        // git's own, which include a branch name and a commit subject.
        let listing = "stash@{0}\0d1ed8f2a\0WIP on main: 1a2b3c4 fix: retry\nstash@{1}\0a3c9b7e1\0On main: half done\n";

        let stashes = parse_stashes(listing).expect("reads the entries");

        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[0].reference, "stash@{0}");
        assert_eq!(stashes[0].commit, "d1ed8f2a");
        assert_eq!(stashes[0].message, "WIP on main: 1a2b3c4 fix: retry");
        assert_eq!(stashes[1].reference, "stash@{1}");
        assert_eq!(stashes[1].commit, "a3c9b7e1");
        assert_eq!(stashes[1].message, "On main: half done");
    }

    #[test]
    fn parse_stashes_leaves_out_a_line_that_is_not_an_entry() {
        // What a signed stash looks like with signature verification on: git
        // writes the verification line to the same output as the entries.
        let listing = "Good \"git\" signature for test@example.com with ED25519 key SHA256:abc\nstash@{0}\0d1ed8f2a\0On main: a stash\n";

        let stashes = parse_stashes(listing).expect("reads the entries");

        assert_eq!(stashes.len(), 1);
        assert_eq!(stashes[0].reference, "stash@{0}");
        assert_eq!(stashes[0].commit, "d1ed8f2a");
        assert_eq!(stashes[0].message, "On main: a stash");
    }

    #[test]
    fn parse_stashes_refuses_a_line_that_carries_a_separator_but_no_entry() {
        // A line that has the separator is claiming to be an entry, so one with
        // too few or too many fields is output bay does not understand rather
        // than noise to drop.
        for listing in [
            "stash@{0}\0d1ed8f2a\n",
            "stash@{0}\0d1ed8f2a\0On main: a stash\0one field too many\n",
        ] {
            let reason = parse_stashes(listing).expect_err("refuses the entry");

            assert!(
                reason.starts_with("git stash list reported an entry bay cannot read: "),
                "unexpected reason: {reason}"
            );
        }
    }

    #[test]
    fn parse_stashes_reads_nothing_from_nothing() {
        assert!(parse_stashes("").expect("reads no entries").is_empty());
    }
}
