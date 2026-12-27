use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn add_checks_out_the_remotes_default_branch() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo_on(&source, "trunk");
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let bay = workbays_root(directory.path()).join("fix-retry");

    success(&run_with_git_config(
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
        git_stdout(&bay.join("repo"), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "trunk"
    );
}

#[test]
fn add_prints_the_project_as_json() {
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

    let stdout = success(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
            "--json",
        ],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay.join("repo"),
            "name": "repo",
            "url": "https://example.invalid/repo.git",
            "source": null,
        })
    );
}

#[test]
fn add_targets_the_bay_that_holds_the_working_directory() {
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

    let stdout = success(&run_with_git_config(
        directory.path(),
        &bay,
        &git_config,
        &["add", "https://example.invalid/repo.git"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from https://example.invalid/repo.git\n"
    );
    assert!(bay.join("repo").join("README.md").is_file());
}

#[test]
fn add_refuses_an_existing_project_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::create_dir_all(bay.join("repo")).expect("creates the occupied directory");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot add a project to {}: it already exists; if an earlier add was interrupted, remove the leftover and retry\n",
            bay.join("repo").display()
        )
    );
    assert!(
        bay.join("repo").is_dir(),
        "a refused add changed the existing directory"
    );
}

#[test]
fn add_refuses_a_file_where_the_project_belongs() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("repo"), "not a project").expect("writes a file");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot add a project to {}: it already exists; if an earlier add was interrupted, remove the leftover and retry\n",
            bay.join("repo").display()
        )
    );
    assert_eq!(
        fs::read_to_string(bay.join("repo")).expect("reads"),
        "not a project"
    );
}

#[test]
fn add_removes_the_directory_when_the_clone_fails() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let missing = directory.path().join("missing");
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &missing,
    );
    let destination = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let stderr = failure(&run_with_git_config(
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

    assert!(
        stderr.starts_with(&format!(
            "bay: cloning https://example.invalid/repo.git into {}: ",
            destination.display()
        )),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("does not appear to be a git repository"),
        "git's explanation is missing: {stderr}"
    );
    assert!(
        !stderr.contains("Cloning into"),
        "git's progress line was reported as the failure: {stderr}"
    );
    assert!(
        !destination.exists(),
        "the failed clone left a directory behind"
    );
}

#[test]
fn add_removes_a_clone_that_failed_after_writing_files() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo(&source);

    // A tree entry longer than the filesystem allows lets the clone write its
    // git data and then fail during checkout, leaving a populated directory for
    // the cleanup to remove.
    let blob_file = directory.path().join("blob");
    fs::write(&blob_file, "x").expect("writes a blob");
    let blob_file = blob_file.to_str().expect("the path is UTF-8").to_owned();
    let blob = git_stdout(&source, &["hash-object", "-w", &blob_file])
        .trim()
        .to_owned();
    let long_name = "a".repeat(300);
    let cacheinfo = format!("100644,{blob},{long_name}");
    git_in(
        &source,
        &["update-index", "--add", "--cacheinfo", &cacheinfo],
    );
    let tree = git_stdout(&source, &["write-tree"]).trim().to_owned();
    let commit = git_stdout(&source, &["commit-tree", &tree, "-m", "long path"])
        .trim()
        .to_owned();
    git_in(&source, &["update-ref", "refs/heads/main", &commit]);

    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let destination = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let stderr = failure(&run_with_git_config(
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

    assert!(
        stderr.contains("unable to checkout working tree"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !stderr.contains("Cloning into"),
        "git's progress line was reported as the failure: {stderr}"
    );
    assert!(
        !stderr.contains("You can inspect what was checked out"),
        "git's checkout instructions reached the user after the clone was removed: {stderr}"
    );
    assert!(
        stderr.contains("the directory was removed"),
        "the error did not say the directory was removed: {stderr}"
    );
    assert!(
        !destination.exists(),
        "the failed clone left its files behind"
    );
}

#[test]
fn add_rejects_urls_bay_cannot_clone() {
    let directory = TempDir::new().expect("temp dir");

    for url in [
        "git://example.invalid/repo.git",
        "http://example.invalid/repo.git",
    ] {
        let stderr = failure(&run_in(
            directory.path(),
            &["add", url, "--bay", "fix-retry"],
        ));

        assert_eq!(
            stderr,
            format!(
                "bay: invalid repository URL \"{url}\": use an https:// or ssh:// URL, or the user@host:path form\n"
            )
        );
    }

    assert!(
        !workbays_root(directory.path()).exists(),
        "a rejected URL created the workbays directory"
    );
}

#[test]
fn add_rejects_a_repository_name_that_cannot_be_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let url = "https://example.invalid/.hidden";

    let stderr = failure(&run_in(
        directory.path(),
        &["add", url, "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot add a project from \"{url}\": the repository name \".hidden\" cannot be used as a directory name\n"
        )
    );
    assert!(
        !workbays_root(directory.path()).exists(),
        "a rejected repository name created the workbays directory"
    );
}

#[test]
fn add_rejects_a_transport_that_runs_a_command() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "ext::sh", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: invalid repository URL \"ext::sh\": use an https:// or ssh:// URL, or the user@host:path form\n"
    );
}

#[test]
fn add_rejects_an_invalid_slug() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "Fix-Retry",
        ],
    ));

    assert!(
        stderr.starts_with("bay: invalid slug \"Fix-Retry\":"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn add_fails_for_a_bay_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stderr,
        format!("bay: no bay at {}\n", root.join("fix-retry").display())
    );
}

#[test]
fn add_fails_without_a_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(
        directory.path(),
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stderr,
        "bay: workbays_root uses ~ but HOME is not set to an absolute path\n"
    );
}

#[test]
fn add_takes_the_bay_option_before_the_target() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    create_repo_with_origin(&library.join("repo"), "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stdout = success(&run_in(
        directory.path(),
        &["add", "--bay", "fix-retry", "repo"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert!(
        workbays_root(directory.path())
            .join("fix-retry")
            .join("repo")
            .join(".git")
            .is_dir(),
        "the project was not added to the named bay"
    );
}

#[test]
fn add_copies_a_project_from_the_library() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");

    let stdout = success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert_eq!(
        fs::read_to_string(bay.join("repo").join("README.md")).expect("reads"),
        "readme\n"
    );
    assert!(
        bay.join("repo").join(".git").is_dir(),
        "the project is not a full checkout"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/repo.git",
        "the copy did not keep the source's origin"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["remote", "get-url", "local"]).trim(),
        source.display().to_string(),
        "the copy does not record where it came from"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["status", "--porcelain"]),
        ""
    );
    assert_eq!(
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        manifest,
        "adding a project changed the manifest"
    );
    assert_eq!(
        git_stdout(&source, &["status", "--porcelain"]),
        "",
        "copying changed the source"
    );
}

#[test]
fn add_copies_only_tracked_entries_and_discards_uncommitted_changes() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::write(source.join(".gitignore"), "node_modules\n").expect("writes the ignore file");
    git_in(&source, &["add", ".gitignore"]);
    git_in(&source, &["commit", "-m", "ignore"]);
    fs::create_dir_all(source.join("node_modules")).expect("creates ignored output");
    fs::write(source.join("node_modules/junk.js"), "junk\n").expect("writes ignored output");
    fs::write(source.join("scratch.txt"), "scratch\n").expect("writes an untracked file");
    fs::write(source.join("README.md"), "changed\n").expect("changes a tracked file");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        fs::read_to_string(bay.join("README.md")).expect("reads"),
        "readme\n",
        "the copy kept an uncommitted change"
    );
    assert!(
        !bay.join("node_modules").exists(),
        "the copy kept ignored output"
    );
    assert!(
        !bay.join("scratch.txt").exists(),
        "the copy kept an untracked file"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
    assert_eq!(
        fs::read_to_string(source.join("README.md")).expect("reads"),
        "changed\n",
        "copying changed the source"
    );
    assert!(source.join("node_modules/junk.js").exists());
    assert!(source.join("scratch.txt").exists());
}

#[cfg(unix)]
#[test]
fn add_copies_a_tracked_symlink_whose_target_is_missing() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    std::os::unix::fs::symlink("missing.txt", source.join("dangling")).expect("creates the link");
    git_in(&source, &["add", "dangling"]);
    git_in(&source, &["commit", "-m", "link"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        fs::read_link(bay.join("dangling")).expect("reads the link"),
        Path::new("missing.txt")
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
}

#[test]
fn add_by_name_starts_from_origin_when_the_local_default_branch_differs() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");

    let behind_remote = add_project_to_library(directory.path(), &library, "behind", "behind");
    advance_remote(
        directory.path(),
        &behind_remote,
        "behind-pusher",
        "remote.txt",
        "behind remote\n",
    );
    git_in(&library.join("behind"), &["fetch", "--quiet", "origin"]);

    let ahead_remote = add_project_to_library(directory.path(), &library, "ahead", "ahead");
    let ahead_source = library.join("ahead");
    git_in(&ahead_source, &["fetch", "--quiet", "origin"]);
    commit_file(&ahead_source, "local-only.txt", "ahead\n", "ahead local");
    let ahead_source_tip = git_stdout(&ahead_source, &["rev-parse", "main"]);

    let diverged_remote =
        add_project_to_library(directory.path(), &library, "diverged", "diverged");
    let diverged_source = library.join("diverged");
    commit_file(
        &diverged_source,
        "local-only.txt",
        "diverged\n",
        "diverged local",
    );
    advance_remote(
        directory.path(),
        &diverged_remote,
        "diverged-pusher",
        "remote.txt",
        "diverged remote\n",
    );
    git_in(&diverged_source, &["fetch", "--quiet", "origin"]);

    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    for name in ["ahead", "behind", "diverged"] {
        success(&run_in(
            directory.path(),
            &["add", name, "--bay", "fix-retry"],
        ));
    }

    let remote_tip = |remote: &Path| git_stdout(remote, &["rev-parse", "refs/heads/main"]);
    assert_eq!(
        git_stdout(&bay.join("behind"), &["rev-parse", "HEAD"]),
        remote_tip(&behind_remote)
    );
    assert_eq!(
        fs::read_to_string(bay.join("behind").join("remote.txt")).expect("reads the file"),
        "behind remote\n"
    );
    assert_eq!(
        git_stdout(&bay.join("ahead"), &["rev-parse", "HEAD"]),
        remote_tip(&ahead_remote)
    );
    assert!(!bay.join("ahead").join("local-only.txt").exists());
    assert_eq!(
        git_stdout(&ahead_source, &["rev-parse", "main"]),
        ahead_source_tip,
        "copying changed the source's local branch"
    );
    assert_eq!(
        git_stdout(&bay.join("diverged"), &["rev-parse", "HEAD"]),
        remote_tip(&diverged_remote)
    );
    assert!(!bay.join("diverged").join("local-only.txt").exists());
    assert_eq!(
        fs::read_to_string(bay.join("diverged").join("remote.txt")).expect("reads the file"),
        "diverged remote\n"
    );

    git_in(&bay.join("ahead"), &["fetch", "--quiet", "local"]);
    assert_eq!(
        git_stdout(
            &bay.join("ahead"),
            &["rev-parse", "refs/remotes/local/main"]
        ),
        ahead_source_tip,
        "the source's local commit is not recoverable from the copy"
    );
}
