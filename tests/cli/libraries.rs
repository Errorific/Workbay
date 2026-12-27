use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn libraries_update_json_reports_each_project() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let alpha = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    add_project_to_library(directory.path(), &library, "beta", "beta");
    advance_remote(
        directory.path(),
        &alpha,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "projects": [
                {
                    "name": "alpha",
                    "path": library.join("alpha"),
                    "branch": "main",
                    "status": "updated",
                },
                {
                    "name": "beta",
                    "path": library.join("beta"),
                    "branch": "main",
                    "status": "up_to_date",
                },
            ],
            "failed_count": 0,
            "failed_projects": [],
            "aborted": false,
            "not_attempted": 0,
        })
    );
}

#[test]
fn libraries_update_fetches_but_leaves_a_dirty_default_branch() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    fs::write(source.join("README.md"), "local changes\n").expect("writes a file");
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: the working tree has changes\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        git_stdout(&source, &["rev-parse", "refs/remotes/origin/main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
    assert_eq!(
        fs::read_to_string(source.join("README.md")).expect("reads the file"),
        "local changes\n"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [{
                "name": "alpha",
                "path": source,
                "branch": "main",
                "status": "fetched",
                "reason": "the working tree has changes",
            }],
            "failed_count": 0,
            "failed_projects": [],
            "aborted": false,
            "not_attempted": 0,
        })
    );
}

#[test]
fn libraries_update_fetches_but_leaves_a_checkout_with_untracked_files() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    fs::write(source.join("scratch.txt"), "untracked\n").expect("writes a file");
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: the working tree has changes\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("scratch.txt")).expect("reads the file"),
        "untracked\n"
    );
}

#[test]
fn libraries_update_does_not_overwrite_ignored_files() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "secret.txt\n", "ignore secret");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    fs::write(pusher.join("secret.txt"), "remote\n").expect("writes the file");
    git_in(&pusher, &["add", "-f", "secret.txt"]);
    git_in(
        &pusher,
        &["commit", "--quiet", "-m", "track an ignored path"],
    );
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::write(source.join("secret.txt"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: secret.txt\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("secret.txt")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_does_not_overwrite_an_ignored_file_on_a_rename_destination() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "new.txt\n", "ignore new");
    commit_file(&source, "old.txt", "old\n", "add old");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    git_in(&pusher, &["mv", "old.txt", "new.txt"]);
    git_in(&pusher, &["commit", "--quiet", "-m", "rename old"]);
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::write(source.join("new.txt"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: new.txt\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("old.txt")).expect("reads the tracked file"),
        "old\n"
    );
    assert_eq!(
        fs::read_to_string(source.join("new.txt")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_does_not_replace_an_ignored_file_with_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "build\n", "ignore build");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    fs::create_dir(pusher.join("build")).expect("creates the directory");
    fs::write(pusher.join("build/out.txt"), "remote\n").expect("writes the file");
    git_in(&pusher, &["add", "-f", "build/out.txt"]);
    git_in(&pusher, &["commit", "--quiet", "-m", "add a directory"]);
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::write(source.join("build"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: build\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("build")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_does_not_replace_an_ignored_directory_with_a_file() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "build/*\n", "ignore build contents");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    fs::write(pusher.join("build"), "remote\n").expect("writes the file");
    git_in(&pusher, &["add", "-f", "build"]);
    git_in(&pusher, &["commit", "--quiet", "-m", "add a file"]);
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::create_dir(source.join("build")).expect("creates the directory");
    fs::write(source.join("build/local.txt"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: build\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("build/local.txt")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_fetches_without_recurring_into_submodules() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("the path is UTF-8"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "--quiet", "-m", "add submodule"]);
    git_in(&source, &["push", "--quiet", "origin", "main"]);
    let missing = directory.path().join("missing-submodule.git");
    git_in(
        &source,
        &[
            "config",
            "submodule.vendor.url",
            missing.to_str().expect("the path is UTF-8"),
        ],
    );
    git_in(&source, &["config", "fetch.recurseSubmodules", "true"]);
    git_in(&source, &["config", "submodule.recurse", "true"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "✓ alpha already up to date (main)\n1 project: 1 up to date\n"
    );
}

#[test]
fn libraries_update_leaves_a_default_branch_checked_out_in_another_worktree() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    git_in(&source, &["switch", "-c", "feature"]);
    let linked = directory.path().join("linked");
    git_in(
        &source,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("the path is UTF-8"),
            "main",
        ],
    );
    let before = git_stdout(&source, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: main is checked out in another worktree\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(git_stdout(&linked, &["rev-parse", "HEAD"]), before);
    assert_eq!(
        git_stdout(&source, &["rev-parse", "refs/remotes/origin/main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_advances_the_default_branch_while_head_is_detached() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let detached_at = git_stdout(&source, &["rev-parse", "HEAD"]);
    git_in(&source, &["switch", "--detach"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(stdout, "✓ alpha updated (main)\n1 project: 1 updated\n");
    assert_eq!(
        git_stdout(&source, &["rev-parse", "HEAD"]),
        detached_at,
        "the detached HEAD was moved"
    );
    assert_eq!(
        git_stdout(&source, &["rev-parse", "main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_reports_when_the_local_default_branch_is_missing() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    git_in(&source, &["fetch", "--quiet", "origin"]);
    git_in(
        &source,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git_in(&source, &["switch", "--detach"]);
    git_in(&source, &["branch", "-D", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: no local main branch\n1 project: 1 fetched only\n"
    );
}

#[cfg(unix)]
#[test]
fn libraries_update_ignores_hooks_that_would_abort_git_operations() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );

    let beta_remote = add_project_to_library(directory.path(), &library, "beta", "beta");
    let beta = library.join("beta");
    git_in(&beta, &["switch", "-c", "feature"]);
    advance_remote(
        directory.path(),
        &beta_remote,
        "beta-pusher",
        "remote.txt",
        "updated\n",
    );

    for repository in [&source, &beta] {
        let hook = repository
            .join(".git")
            .join("hooks")
            .join("reference-transaction");
        fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("writes the hook");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))
            .expect("makes the hook executable");
    }
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_update_report(
        &stdout,
        &["✓ alpha updated (main)", "✓ beta updated (main)"],
        "2 projects: 2 updated",
    );
    for (repository, remote) in [(&source, &remote), (&beta, &beta_remote)] {
        assert_eq!(
            git_stdout(repository, &["rev-parse", "main"]),
            git_stdout(remote, &["rev-parse", "refs/heads/main"])
        );
    }
}

#[test]
fn libraries_update_advances_the_default_branch_when_another_branch_is_checked_out() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    git_in(&source, &["switch", "-c", "feature"]);
    fs::write(source.join("README.md"), "feature work\n").expect("writes a file");
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(stdout, "✓ alpha updated (main)\n1 project: 1 updated\n");
    assert_eq!(
        git_stdout(&source, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(
        fs::read_to_string(source.join("README.md")).expect("reads the file"),
        "feature work\n"
    );
    assert_eq!(
        git_stdout(&source, &["rev-parse", "main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_reports_ahead_busy_and_diverged_branches() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let ahead = library.join("ahead");
    add_project_to_library(directory.path(), &library, "ahead", "ahead");
    commit_file(&ahead, "local.txt", "ahead\n", "ahead local");

    let busy_remote = add_project_to_library(directory.path(), &library, "busy", "busy");
    let busy = library.join("busy");
    let busy_before = git_stdout(&busy, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &busy_remote,
        "busy-pusher",
        "remote.txt",
        "updated\n",
    );
    fs::write(busy.join(".git").join("index.lock"), "").expect("writes the lock");

    let diverged_remote =
        add_project_to_library(directory.path(), &library, "diverged", "diverged");
    let diverged = library.join("diverged");
    commit_file(&diverged, "local.txt", "diverged\n", "diverged local");
    let diverged_before = git_stdout(&diverged, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &diverged_remote,
        "diverged-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_update_report(
        &stdout,
        &[
            "- ahead fetched; main not updated: local main is ahead of origin/main",
            "- busy fetched; main not updated: the checkout is in the middle of an operation (index.lock)",
            "- diverged fetched; main not updated: local main has diverged from origin/main",
        ],
        "3 projects: 3 fetched only",
    );
    assert_eq!(git_stdout(&busy, &["rev-parse", "main"]), busy_before);
    assert_eq!(
        git_stdout(&busy, &["rev-parse", "refs/remotes/origin/main"]),
        git_stdout(&busy_remote, &["rev-parse", "refs/heads/main"])
    );
    assert_eq!(
        git_stdout(&diverged, &["rev-parse", "main"]),
        diverged_before
    );
}

#[test]
fn libraries_update_skips_a_project_without_an_origin() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha skipped: no origin remote\n1 project: 1 skipped\n"
    );
}

fn assert_partial_failure_report(stdout: &str) {
    let mut lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.pop(), Some("2 projects: 1 updated, 1 failed"));
    assert_eq!(lines.len(), 2, "unexpected stdout: {stdout}");
    assert!(lines.contains(&"✓ beta updated (main)"));
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("✗ alpha failed: ")),
        "unexpected stdout: {stdout}"
    );
}

fn assert_partial_failure_json(value: &serde_json::Value, alpha: &Path) {
    assert_eq!(value["projects"][0]["status"], "failed");
    assert_eq!(value["projects"][1]["status"], "up_to_date");
    assert_eq!(value["failed_count"], serde_json::json!(1));
    assert_eq!(
        value["failed_projects"],
        serde_json::json!([{
            "name": "alpha",
            "path": alpha,
            "reason": value["projects"][0]["reason"],
        }])
    );
    assert_eq!(value["aborted"], serde_json::json!(false));
    assert_eq!(value["not_attempted"], serde_json::json!(0));
}

#[test]
fn libraries_update_continues_after_a_fetch_failure_and_exits_nonzero() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let missing = directory.path().join("missing.git");
    let alpha = library.join("alpha");
    create_repo_with_origin(&alpha, missing.to_str().expect("the path is UTF-8"));
    let beta_remote = add_project_to_library(directory.path(), &library, "beta", "beta");
    advance_remote(
        directory.path(),
        &beta_remote,
        "beta-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let output = run_in(directory.path(), &["libraries", "update"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 2 projects\n");
    assert_partial_failure_report(&stdout);
    assert_eq!(
        git_stdout(&library.join("beta"), &["rev-parse", "main"]),
        git_stdout(&beta_remote, &["rev-parse", "refs/heads/main"])
    );

    let output = run_in(directory.path(), &["libraries", "update", "--json"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 2 projects\n");
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_partial_failure_json(&value, &alpha);
}

#[test]
fn libraries_update_reports_nothing_when_no_projects_are_configured() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));
    assert_eq!(stdout, "No projects in the configured project libraries\n");

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [],
            "failed_count": 0,
            "failed_projects": [],
            "aborted": false,
            "not_attempted": 0,
        })
    );
}

#[test]
fn libraries_update_reports_a_default_branch_origin_does_not_have() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = directory.path().join("empty-remote.git");
    create_bare_repo(&remote);
    let source = library.join("alpha");
    create_repo_with_origin(&source, remote.to_str().expect("the path is UTF-8"));
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: origin has no main branch\n1 project: 1 fetched only\n"
    );
}

#[test]
fn libraries_update_fails_when_no_default_branch_is_known() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = directory.path().join("empty-remote.git");
    create_bare_repo(&remote);
    let source = library.join("alpha");
    create_repo_on(&source, "develop");
    git_in(
        &source,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("the path is UTF-8"),
        ],
    );
    write_library_config(directory.path(), &[&library]);

    let output = run_in(directory.path(), &["libraries", "update"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 1 projects\n");
    assert!(
        stdout.starts_with("✗ alpha failed: cannot find the default branch:"),
        "unexpected stdout: {stdout}"
    );
    assert!(stdout.ends_with("1 project: 1 failed\n"));
}

#[test]
fn libraries_update_filters_and_accepts_repeated_library_paths() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let alpha_remote = add_project_to_library(directory.path(), &first, "alpha", "alpha");
    let beta_remote = add_project_to_library(directory.path(), &second, "beta", "beta");
    advance_remote(
        directory.path(),
        &alpha_remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    advance_remote(
        directory.path(),
        &beta_remote,
        "beta-pusher",
        "remote.txt",
        "updated\n",
    );
    let alpha_before = git_stdout(&first.join("alpha"), &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&first, &second]);

    let first_arg = first.to_str().expect("the path is UTF-8");
    let second_arg = second.to_str().expect("the path is UTF-8");
    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--library", second_arg],
    ));
    assert_eq!(stdout, "✓ beta updated (main)\n1 project: 1 updated\n");
    assert_eq!(
        git_stdout(&first.join("alpha"), &["rev-parse", "main"]),
        alpha_before
    );

    let stdout = success(&run_in(
        directory.path(),
        &[
            "libraries",
            "update",
            "--library",
            second_arg,
            "--library",
            first_arg,
        ],
    ));
    assert_update_report(
        &stdout,
        &["✓ alpha updated (main)", "✓ beta already up to date (main)"],
        "2 projects: 1 updated, 1 up to date",
    );

    let stderr = failure(&run_in(
        directory.path(),
        &["libraries", "update", "--library", "relative"],
    ));
    assert_eq!(
        stderr,
        "bay: --library must be an absolute path: relative\n"
    );

    let unknown = directory.path().join("unknown");
    let stderr = failure(&run_in(
        directory.path(),
        &[
            "libraries",
            "update",
            "--library",
            unknown.to_str().expect("the path is UTF-8"),
        ],
    ));
    assert_eq!(
        stderr,
        format!(
            "bay: project library {} is not configured\n",
            unknown.display()
        )
    );
}

#[test]
fn libraries_update_expands_a_tilde_in_the_library_option() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("lib");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\n\n[[project_library]]\npath = \"~/lib\"\n",
            workbays_root(directory.path()).display()
        ),
    );

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--library", "~/lib"],
    ));

    assert_eq!(stdout, "✓ alpha updated (main)\n1 project: 1 updated\n");
}

#[test]
fn libraries_update_includes_shadowed_checkouts() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let first_remote = add_project_to_library(directory.path(), &first, "alpha", "first-alpha");
    let second_remote = add_project_to_library(directory.path(), &second, "alpha", "second-alpha");
    advance_remote(
        directory.path(),
        &first_remote,
        "first-pusher",
        "remote.txt",
        "updated\n",
    );
    advance_remote(
        directory.path(),
        &second_remote,
        "second-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&first, &second]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_update_report(
        &stdout,
        &["✓ alpha updated (main)", "✓ alpha updated (main)"],
        "2 projects: 2 updated",
    );
    for (library, remote) in [(&first, &first_remote), (&second, &second_remote)] {
        assert_eq!(
            git_stdout(&library.join("alpha"), &["rev-parse", "main"]),
            git_stdout(remote, &["rev-parse", "refs/heads/main"])
        );
    }
}

#[test]
fn add_clones_a_repository_into_the_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo(&source);
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");

    let stdout = success(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from https://example.invalid/repo.git\n"
    );
    assert_eq!(
        fs::read_to_string(bay.join("repo").join("README.md")).expect("reads"),
        "readme\n"
    );
    assert!(
        bay.join("repo").join(".git").is_dir(),
        "the project is not a full clone"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/repo.git",
        "the clone did not keep the URL it was given as origin"
    );
    assert_eq!(
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        manifest,
        "adding a project changed the manifest"
    );
}
