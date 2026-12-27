use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn status_checks_a_project_against_the_local_checkout_it_came_from() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project) = bay_with_local_only_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The copy records what the checkout held, so the branch the project
    // started on is stored there rather than counted as its whole history.
    let recorded = git_stdout(
        &project,
        &["for-each-ref", "--format=%(refname)", "refs/remotes/local"],
    );
    assert!(
        recorded
            .lines()
            .any(|line| line == "refs/remotes/local/main"),
        "the copy did not record the checkout's branches: {recorded}"
    );
    // Newer git records a remote's head on fetch, so the helper turns that off
    // and this can only come from the copy recording it.
    assert_eq!(
        git_stdout(
            &project,
            &["symbolic-ref", "--quiet", "refs/remotes/local/HEAD"]
        )
        .trim(),
        "refs/remotes/local/main"
    );

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  no-origin: clean\n"
        )
    );
    assert_eq!(
        stderr,
        "warning: no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine\n"
    );

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        stderr,
        "warning: no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine\n"
    );
    assert_eq!(
        value["projects"][0]["remotes"],
        serde_json::json!(["local"])
    );
    assert_eq!(value["projects"][0]["status"], serde_json::json!("clean"));
    assert_eq!(value["projects"][0]["branches"], serde_json::json!([]));
}

#[test]
fn status_reports_a_commit_the_local_checkout_does_not_have() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project) = bay_with_local_only_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "changed\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "local work"]);

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  no-origin: dirty\n    branch main: 1 commit on no remote\n"
        )
    );
    assert_eq!(stderr, "");

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: no-origin has 1 branch with commits on no remote; use --force to archive it anyway\n",
            bay.display()
        )
    );
}

#[test]
fn add_does_not_fetch_local_for_a_project_that_has_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (_bay, project, _remote) = bay_with_project(directory.path());

    // `local` is left out of the checks for a project that has a remote of its
    // own, so nothing is read from it and nothing is recorded.
    assert_eq!(
        git_stdout(
            &project,
            &["for-each-ref", "--format=%(refname)", "refs/remotes/local"],
        ),
        ""
    );
}

#[test]
fn status_does_not_report_a_branch_squash_merged_into_the_local_checkout() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project) = bay_with_local_only_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The branch exists only in the bay.
    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);

    // The checkout the project came from takes the same change by squash.
    let source = directory.path().join("src").join("no-origin");
    git_in(&source, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(source.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&source, &["commit", "--quiet", "-am", "branch work"]);
    git_in(&source, &["switch", "--quiet", "main"]);
    git_in(&source, &["merge", "--quiet", "--squash", "fix-retry"]);
    git_in(&source, &["commit", "--quiet", "-m", "squash of fix-retry"]);
    // The branch is deleted on merge, as it is in the flow this tests, so the
    // bay's commit is on no remote reference and only containment can store it.
    git_in(&source, &["branch", "--quiet", "-D", "fix-retry"]);

    // Containment is judged against what this bay last fetched.
    git_in(&project, &["fetch", "--quiet", "local"]);

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  no-origin: clean\n"
        )
    );
    assert_eq!(
        stderr,
        "warning: no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine\n"
    );
}

#[test]
fn status_reports_a_project_with_no_remote_at_all() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    // A checkout made in the bay by hand has nowhere to store anything.
    let handmade = bay.join("handmade");
    create_repo(&handmade);

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  handmade: dirty\n    no remote to push to, so nothing in it is stored anywhere else\n"
        )
    );
    assert_eq!(stderr, "");

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: handmade has no remote to push to, so nothing in it is stored anywhere else; use --force to archive it anyway\n",
            bay.display()
        )
    );
}

#[test]
fn status_does_not_let_a_tag_hide_an_unpushed_branch() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "wip\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "wip work"]);
    // A tag of the same name at a published commit shadows the branch when git
    // is given the short name, which is how a branch reported clean could be
    // archived with its work nowhere else.
    git_in(&project, &["tag", "wip", "origin/main"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch wip: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_reports_a_branch_git_cannot_merge_into_the_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "from the branch\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);

    // The remote moves the same file a different way, so merging the branch
    // into it conflicts instead of settling either way. A branch git cannot
    // judge is not stored.
    let other = directory.path().join("other");
    git_in(
        directory.path(),
        &[
            "clone",
            "--quiet",
            remote.to_str().expect("the path is UTF-8"),
            "other",
        ],
    );
    fs::write(other.join("README.md"), "from main\n").expect("writes a file");
    git_in(&other, &["commit", "--quiet", "-am", "main work"]);
    git_in(&other, &["push", "--quiet", "origin", "main"]);
    git_in(&project, &["fetch", "--quiet", "origin"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch wip: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_reports_every_project_in_order() {
    let directory = TempDir::new().expect("temp dir");
    add_project(directory.path(), "beta");
    add_project(directory.path(), "alpha");
    let library = directory.path().join("src");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(
        directory.path(),
        &["add", "beta", "--bay", "fix-retry"],
    ));
    success(&run_in(
        directory.path(),
        &["add", "alpha", "--bay", "fix-retry"],
    ));

    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(bay.join("beta").join("README.md"), "beta\n").expect("writes a file");
    fs::write(bay.join("alpha").join("README.md"), "alpha\n").expect("writes a file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  alpha: dirty\n    M README.md\n  beta: dirty\n    M README.md\n"
        )
    );

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: alpha has 1 uncommitted change; beta has 1 uncommitted change; use --force to archive it anyway\n",
            bay.display()
        )
    );
}

#[test]
fn status_reports_an_invalid_slug_before_the_configuration() {
    let directory = TempDir::new().expect("temp dir");

    // With no usable HOME the configuration cannot be resolved either, so the
    // slug error proves which of the two is checked first.
    let stderr = failure(&run_without_home(
        directory.path(),
        &["status", "--bay", "Fix-Retry"],
    ));

    assert!(
        stderr.starts_with("bay: invalid slug \"Fix-Retry\":"),
        "unexpected stderr: {stderr}"
    );
}
