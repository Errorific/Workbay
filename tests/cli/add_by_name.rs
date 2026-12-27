use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn add_by_name_starts_on_the_default_branch_and_drops_inherited_work() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(&source, &["switch", "-c", "other-task"]);
    fs::write(source.join("work.md"), "work\n").expect("writes a file");
    git_in(&source, &["add", "work.md"]);
    git_in(&source, &["commit", "-m", "work"]);
    fs::write(source.join("README.md"), "stashed\n").expect("changes a tracked file");
    git_in(&source, &["stash"]);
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
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(
        git_stdout(
            &bay,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"]
        )
        .trim(),
        "main",
        "the copy kept a branch that belongs to another task"
    );
    assert_eq!(
        git_stdout(&bay, &["stash", "list"]),
        "",
        "the copy kept the source's stash"
    );
    assert!(!bay.join("work.md").exists());

    assert!(
        git_stdout(&source, &["branch", "--list", "other-task"]).contains("other-task"),
        "copying removed the source's branch"
    );
    assert_eq!(
        git_stdout(&source, &["stash", "list"]).lines().count(),
        1,
        "copying removed the source's stash"
    );
}

#[test]
fn add_by_name_uses_the_branch_the_remote_records_as_default() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_on(&source, "staging");
    git_in(
        &source,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ],
    );
    git_in(
        &source,
        &["update-ref", "refs/remotes/origin/staging", "HEAD"],
    );
    git_in(
        &source,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/staging",
        ],
    );
    // No local branch, so the branch has to come from the remote's record.
    git_in(&source, &["checkout", "--detach"]);
    git_in(&source, &["branch", "-D", "staging"]);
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
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "staging"
    );
}

#[test]
fn add_by_name_falls_back_to_master() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    create_repo_with_origin(&library.join("repo"), "https://example.invalid/repo.git");
    git_in(&library.join("repo"), &["branch", "-m", "main", "master"]);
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
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "master"
    );
}

#[test]
fn add_by_name_fails_when_no_default_branch_is_known() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_on(&source, "develop");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: copying {} into {}: cannot find the default branch: refs/remotes/origin/HEAD does not name one that exists, and there is no local main or master; the directory was removed\n",
            source.display(),
            bay.join("repo").display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_refuses_a_repository_that_is_busy() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    fs::write(source.join(".git").join("index.lock"), "").expect("writes the lock");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot copy {}: it is in the middle of an operation (index.lock); finish or stop it and retry\n",
            source.display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_refuses_a_repository_without_commits() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    fs::create_dir_all(&source).expect("creates the repository directory");
    git_in(&source, &["init", "--initial-branch=main"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot copy {}: the repository has no commits\n",
            source.display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_warns_when_the_source_has_no_origin() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert_eq!(
        stderr,
        "warning: ~/library/repo has no remote, so the project's only remote is the checkout it came from\n"
    );
    assert_eq!(
        git_stdout(&bay, &["remote", "get-url", "local"]).trim(),
        source.display().to_string()
    );
}

#[test]
fn add_by_name_reports_the_project_as_json() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stdout = success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay.join("repo"),
            "name": "repo",
            "url": "https://example.invalid/repo.git",
            "source": source,
        })
    );
}

#[test]
fn add_by_name_searches_libraries_in_order() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo_with_origin(&first.join("repo"), "https://example.invalid/first.git");
    create_repo_with_origin(&second.join("repo"), "https://example.invalid/second.git");
    write_library_config(directory.path(), &[&first, &second]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/first.git"
    );
    assert_eq!(
        git_stdout(&bay, &["remote", "get-url", "local"]).trim(),
        first.join("repo").display().to_string()
    );
}

#[test]
fn add_by_name_skips_missing_libraries_and_plain_directories() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("missing");
    let plain = directory.path().join("plain");
    let real = directory.path().join("real");
    fs::create_dir_all(plain.join("repo")).expect("creates a directory that is not a repository");
    create_repo_with_origin(&real.join("repo"), "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&missing, &plain, &real]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stdout = success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stdout.ends_with("from ~/real/repo\n"),
        "unexpected stdout: {stdout}"
    );
}

#[test]
fn add_by_name_does_not_treat_a_worktree_as_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let checkout = directory.path().join("checkout");
    create_repo(&checkout);
    let library = directory.path().join("library");
    fs::create_dir_all(&library).expect("creates the library");
    let worktree = library.join("repo");
    git_in(
        &checkout,
        &[
            "worktree",
            "add",
            "-b",
            "linked",
            worktree.to_str().expect("a UTF-8 path"),
        ],
    );
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\" in any project library: searched {}\n",
            library.display()
        )
    );
}

#[test]
fn add_cleans_ignored_files_inside_a_tracked_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::write(source.join(".gitignore"), "generated\n").expect("writes the ignore file");
    fs::create_dir_all(source.join("src/generated")).expect("creates the ignored directory");
    fs::write(source.join("src/main.rs"), "fn main() {}\n").expect("writes a tracked file");
    fs::write(source.join("src/generated/out.rs"), "generated\n").expect("writes ignored output");
    git_in(&source, &["add", ".gitignore", "src/main.rs"]);
    git_in(&source, &["commit", "-m", "src"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        bay.join("src/main.rs").exists(),
        "the tracked file inside the directory was not copied"
    );
    assert!(
        !bay.join("src/generated").exists(),
        "the copy kept ignored output inside a tracked directory"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
    assert!(
        source.join("src/generated/out.rs").exists(),
        "copying changed the source"
    );
}

#[test]
fn add_cleans_an_initialised_submodule() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    fs::write(source.join("vendor/junk.txt"), "junk\n").expect("writes inside the submodule");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        !bay.join("vendor/junk.txt").exists(),
        "the copy kept an untracked file inside a submodule"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
    assert_eq!(
        git_stdout(&bay, &["submodule", "status"]).lines().count(),
        1,
        "the submodule did not come along"
    );
}

#[test]
fn add_does_not_recurse_into_submodules_when_recording_local_branches() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo(&source);
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    let missing = directory.path().join("missing-submodule.git");
    git_in(
        &source,
        &[
            "config",
            "submodule.vendor.url",
            missing.to_str().expect("a UTF-8 path"),
        ],
    );
    git_in(&source, &["config", "fetch.recurseSubmodules", "true"]);
    git_in(&source, &["config", "submodule.recurse", "true"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert_eq!(
        stderr,
        "warning: ~/library/repo has no remote, so the project's only remote is the checkout it came from\n"
    );
    assert_eq!(
        git_stdout(&bay, &["rev-parse", "main"]),
        git_stdout(&source, &["rev-parse", "main"])
    );
    assert_eq!(
        git_stdout(&bay, &["rev-parse", "refs/remotes/local/main"]),
        git_stdout(&source, &["rev-parse", "main"])
    );
}
