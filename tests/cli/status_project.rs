use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn status_reports_a_clean_project() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay,
            "version": 1,
            "slug": "fix-retry",
            "created_at": created_at,
            "status": "clean",
            "projects": [{
                "name": "project-x",
                "path": project,
                "url": remote,
                "remotes": ["local", "origin"],
                "status": "clean",
                "changes": [],
                "stashes": [],
                "branches": [],
                "detached": null,
                "unreadable": null,
            }],
        })
    );
}

#[test]
fn status_reports_uncommitted_changes_and_leaves_out_ignored_files() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // Committed first, so the ignore file itself is not one of the changes.
    fs::write(project.join(".gitignore"), "ignored/\n").expect("writes the ignore file");
    git_in(&project, &["add", ".gitignore"]);
    git_in(
        &project,
        &["commit", "--quiet", "-m", "ignore build output"],
    );
    git_in(&project, &["push", "--quiet", "origin", "main"]);

    fs::write(project.join("README.md"), "changed\n").expect("modifies a tracked file");
    fs::write(project.join("notes.md"), "scratch\n").expect("writes an untracked file");
    fs::write(project.join("staged.md"), "staged\n").expect("writes a staged file");
    git_in(&project, &["add", "staged.md"]);
    fs::create_dir_all(project.join("ignored")).expect("creates an ignored directory");
    fs::write(project.join("ignored").join("output"), "x").expect("writes an ignored file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M README.md\n    ?? notes.md\n    A staged.md\n"
        )
    );
}

#[test]
fn status_does_not_report_a_file_git_ignores() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join(".gitignore"), "ignored/\n").expect("writes the ignore file");
    git_in(&project, &["add", ".gitignore"]);
    git_in(
        &project,
        &["commit", "--quiet", "-m", "ignore build output"],
    );
    git_in(&project, &["push", "--quiet", "origin", "main"]);
    fs::create_dir_all(project.join("ignored")).expect("creates an ignored directory");
    fs::write(project.join("ignored").join("output"), "x").expect("writes an ignored file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_stops_listing_changes_after_ten_and_still_counts_them() {
    let directory = TempDir::new().expect("temp dir");
    let (_, project, _) = bay_with_project(directory.path());

    for index in 0..12 {
        fs::write(project.join(format!("note-{index}.md")), "scratch\n")
            .expect("writes an untracked file");
    }

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout.lines().last().expect("a last line"),
        "    ... and 2 more",
        "unexpected report: {stdout}"
    );
    assert_eq!(
        stdout.matches("?? note-").count(),
        10,
        "unexpected report: {stdout}"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["projects"][0]["changes"]
            .as_array()
            .expect("an array")
            .len(),
        12,
        "the JSON dropped changes the text left out"
    );
}

#[test]
fn status_reports_a_submodule_that_moved_or_changed() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // A submodule source with two commits, so the submodule can be left on a
    // commit the project does not record.
    let source = directory.path().join("sub-source");
    create_repo(&source);
    fs::write(source.join("README.md"), "second\n").expect("modifies a tracked file");
    git_in(&source, &["commit", "--quiet", "-am", "second"]);
    git_in(
        &project,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "--quiet",
            source.to_str().expect("the path is UTF-8"),
            "sub",
        ],
    );
    git_in(&project, &["commit", "--quiet", "-am", "add the submodule"]);
    git_in(&project, &["push", "--quiet", "origin", "main"]);

    // A submodule in sync with the commit the project records is not a
    // finding, so a check that reported every submodule would be caught here.
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        ),
        "a submodule in sync with the project was reported as a change"
    );

    // A project can configure git to leave submodule changes out. The check
    // passes the flag that overrides it, so the drift is still reported.
    git_in(&project, &["config", "diff.ignoreSubmodules", "all"]);

    let submodule = project.join("sub");
    let recorded = git_stdout(&project, &["rev-parse", "HEAD:sub"]);

    git_in(&submodule, &["checkout", "--quiet", "HEAD^"]);
    assert_ne!(
        git_stdout(&submodule, &["rev-parse", "HEAD"]),
        recorded,
        "the submodule did not move off the commit the project records"
    );
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M sub\n"
        ),
        "a submodule on another commit was not reported"
    );

    // Back on the commit the project records, with a change inside it, which is
    // drift the same flag has to reveal, so the submodule has to be on the
    // recorded commit for this to be a change inside it.
    git_in(&submodule, &["checkout", "--quiet", "main"]);
    assert_eq!(
        git_stdout(&submodule, &["rev-parse", "HEAD"]),
        recorded,
        "the submodule did not return to the commit the project records"
    );
    fs::write(submodule.join("README.md"), "changed\n").expect("modifies a tracked file");
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M sub\n"
        ),
        "a submodule changed inside was not reported"
    );

    // Untracked content inside the submodule is drift too, and git has a
    // setting that hides only that, so the flags have to keep it as well.
    git_in(&submodule, &["restore", "--quiet", "README.md"]);
    assert_eq!(
        git_stdout(&submodule, &["status", "--porcelain"]),
        "",
        "the submodule is not back to its committed content"
    );
    fs::write(submodule.join("untracked.txt"), "scratch\n").expect("writes an untracked file");
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M sub\n"
        ),
        "a submodule with untracked content was not reported"
    );
}

#[test]
fn status_reports_stashes_and_close_refuses_them() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "first change\n").expect("modifies a tracked file");
    git_in(&project, &["stash", "push", "--quiet", "-m", "first stash"]);
    let first = git_stdout(&project, &["rev-parse", "stash@{0}"]);
    fs::write(project.join("README.md"), "second change\n").expect("modifies a tracked file");
    git_in(
        &project,
        &["stash", "push", "--quiet", "-m", "second stash"],
    );
    let second = git_stdout(&project, &["rev-parse", "stash@{0}"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    stash stash@{{0}}: On main: second stash\n    stash stash@{{1}}: On main: first stash\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["status"],
        serde_json::json!("dirty"),
        "a stash did not make the bay dirty"
    );
    assert_eq!(
        value["projects"][0]["stashes"],
        serde_json::json!([
            {
                "reference": "stash@{0}",
                "commit": second.trim(),
                "message": "On main: second stash",
            },
            {
                "reference": "stash@{1}",
                "commit": first.trim(),
                "message": "On main: first stash",
            },
        ])
    );

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: project-x has 2 stashes; use --force to archive it anyway\n",
            bay.display()
        )
    );
    assert!(bay.is_dir(), "a refused close moved the bay");

    let (_, stderr) = success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force"],
    ));
    assert_eq!(
        stderr,
        "warning: forced close archived work that is not stored anywhere else: project-x has 2 stashes\n"
    );
}

#[test]
fn status_reports_a_stash_whose_change_is_on_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The stashed change is committed and pushed as well, so nothing in it is
    // unreachable from the remote. The stash itself is still work that only
    // this checkout holds, and reporting it is why a stash is not judged by
    // containment the way a branch is.
    fs::write(project.join("README.md"), "landed upstream\n").expect("modifies a tracked file");
    git_in(
        &project,
        &["stash", "push", "--quiet", "-m", "landed upstream"],
    );
    git_in(&project, &["stash", "apply", "--quiet"]);
    git_in(&project, &["commit", "--quiet", "-am", "landed upstream"]);
    git_in(&project, &["push", "--quiet", "origin", "main"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    stash stash@{{0}}: On main: landed upstream\n"
        )
    );
}

#[test]
fn status_does_not_report_a_stash_after_it_is_dropped() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "stashed\n").expect("modifies a tracked file");
    git_in(&project, &["stash", "push", "--quiet", "-m", "a stash"]);
    git_in(&project, &["stash", "drop", "--quiet"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_reports_a_branch_whose_commits_are_on_no_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch fix-retry: 1 commit on no remote\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["status"],
        serde_json::json!("dirty"),
        "the bay's status was not derived from its projects"
    );
    assert_eq!(
        value["projects"][0]["branches"],
        serde_json::json!([{"name": "fix-retry", "commits_on_no_remote": 1}])
    );

    git_in(&project, &["push", "--quiet", "-u", "origin", "fix-retry"]);
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_does_not_report_a_branch_squash_merged_into_the_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);
    squash_merge_upstream(directory.path(), &project, &remote, "fix-retry");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_reports_a_branch_with_a_commit_added_after_the_squash() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);
    squash_merge_upstream(directory.path(), &project, &remote, "fix-retry");

    fs::write(project.join("later.txt"), "later\n").expect("writes a file");
    git_in(&project, &["add", "later.txt"]);
    git_in(
        &project,
        &["commit", "--quiet", "-m", "work after the squash"],
    );

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch fix-retry: 2 commits on no remote\n"
        )
    );
}

#[test]
fn status_does_not_count_a_branch_that_only_the_local_remote_holds() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The library checkout has a branch the project was copied without. It
    // comes back through the `local` remote, which names another checkout
    // rather than anything on a remote.
    let source = directory.path().join("src").join("project-x");
    git_in(&source, &["switch", "--quiet", "-c", "other-work"]);
    fs::write(source.join("other.txt"), "other\n").expect("writes a file");
    git_in(&source, &["add", "other.txt"]);
    git_in(&source, &["commit", "--quiet", "-m", "other work"]);

    git_in(&project, &["fetch", "--quiet", "local"]);
    git_in(
        &project,
        &["switch", "--quiet", "-c", "from-local", "local/other-work"],
    );

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch from-local: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_reports_a_detached_head_holding_a_commit_on_no_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "--detach"]);
    fs::write(project.join("README.md"), "detached\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "detached work"]);
    let commit = git_stdout(&project, &["rev-parse", "HEAD"]);
    let commit = commit.trim();

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    detached HEAD at {commit}\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["projects"][0]["detached"],
        serde_json::json!({"commit": commit})
    );
}

#[test]
fn status_does_not_report_a_detached_head_at_a_published_commit() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "--detach", "origin/main"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_reports_a_project_it_cannot_inspect() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    // A git directory that is a file is a linked worktree or a submodule, whose
    // git data lives outside the bay.
    fs::create_dir_all(bay.join("broken")).expect("creates the directory");
    fs::write(bay.join("broken").join(".git"), "gitdir: ../elsewhere\n")
        .expect("writes the git file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  broken: dirty\n    cannot be inspected: its git directory is not a directory inside it, so it is a linked worktree, a submodule, or git cannot read it\n"
        )
    );

    // What could not be read is unknown rather than absent, so the project does
    // not also claim to have no remote.
    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["projects"][0]["remotes"], serde_json::json!([]));
    assert!(
        value["projects"][0]["unreadable"].is_string(),
        "the reason was not reported: {stdout}"
    );
}

#[test]
fn status_reports_nothing_it_read_before_a_project_broke() {
    let directory = TempDir::new().expect("temp dir");
    let (_bay, project, _) = bay_with_project(directory.path());

    // A corrupt index makes `git status` fail while `git remote` still answers,
    // so the project's remote is known and the rest of it is not.
    fs::write(project.join(".git/index"), "not an index\n").expect("corrupts the index");

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    let project = &value["projects"][0];

    assert!(project["unreadable"].is_string(), "{stdout}");
    assert_eq!(project["remotes"], serde_json::json!([]), "{stdout}");
    assert_eq!(project["changes"], serde_json::json!([]), "{stdout}");
    assert_eq!(project["branches"], serde_json::json!([]), "{stdout}");
    assert_eq!(project["detached"], serde_json::json!(null), "{stdout}");

    // Where the project came from is still reported, because it was read before
    // the failure and does not depend on it.
    assert!(project["url"].is_string(), "{stdout}");
}

#[test]
fn status_does_not_merge_against_a_default_branch_that_is_not_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // Local work that only this checkout has: the branch, and a squash merge of
    // it into `main` that was never pushed. The squash leaves `main`'s tree
    // already holding the branch's content without holding its commits.
    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "wip\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "wip work"]);
    git_in(&project, &["switch", "--quiet", "main"]);
    git_in(&project, &["merge", "--quiet", "--squash", "wip"]);
    git_in(&project, &["commit", "--quiet", "-m", "squash wip"]);

    // A hand-edited record of the remote's default branch, pointing at a local
    // branch. Merging against it would find the work already there. Retargeting
    // it also puts local `main`'s commit under `refs/remotes`, which is why
    // `main` itself is not reported: the first test is git's own answer about
    // what the remote references hold, and this guard only covers the
    // containment test that follows it.
    git_in(
        &project,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/heads/main",
        ],
    );

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch wip: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_does_not_report_a_directory_that_is_not_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, _, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::create_dir_all(bay.join("scratch")).expect("creates a scratch directory");
    fs::write(bay.join("notes.md"), "notes\n").expect("writes a file in the bay root");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}
