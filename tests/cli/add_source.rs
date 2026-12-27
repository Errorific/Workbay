use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::support::*;

/// Creates a source whose `main` records one submodule commit and whose
/// `feature` branch, checked out, records another.
fn create_source_with_a_moved_submodule(directory: &Path, library: &Path) -> PathBuf {
    let submodule = directory.join("submodule-source");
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
    git_in(&source, &["switch", "-q", "-c", "feature"]);
    git_in(
        &source.join("vendor"),
        &["commit", "-q", "--allow-empty", "-m", "ahead"],
    );
    git_in(&source, &["add", "vendor"]);
    git_in(&source, &["commit", "-q", "-m", "bump the submodule"]);
    source
}

#[test]
fn add_reports_a_submodule_that_does_not_match_the_default_branch() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    create_source_with_a_moved_submodule(directory.path(), &library);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains(
            "the submodule vendor does not match the default branch, or holds something git will not clean"
        ),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn add_does_not_let_the_copied_configuration_update_submodules() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = create_source_with_a_moved_submodule(directory.path(), &library);
    // With recursion on, a switch would update the submodule instead of
    // leaving it disagreeing with the branch.
    git_in(&source, &["config", "submodule.recurse", "true"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("the submodule vendor does not match the default branch"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn add_refuses_a_source_whose_module_directories_are_linked() {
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
    let modules = directory.path().join("modules");
    fs::rename(source.join(".git/modules"), &modules).expect("moves the module directories");
    std::os::unix::fs::symlink(&modules, source.join(".git/modules"))
        .expect("links the module directories");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("is a link, so the copy would share it with the source"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn add_refuses_a_source_whose_submodule_git_directory_is_linked() {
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
    let vendor = directory.path().join("vendor-module");
    fs::rename(source.join(".git/modules/vendor"), &vendor)
        .expect("moves the submodule git directory");
    std::os::unix::fs::symlink(&vendor, source.join(".git/modules/vendor"))
        .expect("links the submodule git directory");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("is not a directory, so the copy is not self-contained"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !workbays_root(directory.path())
            .join("fix-retry")
            .join("repo")
            .exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_reports_a_worktree_created_inside_a_tracked_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::create_dir_all(source.join("vendor")).expect("creates the vendor directory");
    fs::write(source.join("vendor/tracked.txt"), "v\n").expect("writes a tracked file");
    git_in(&source, &["add", "vendor/tracked.txt"]);
    git_in(&source, &["commit", "-m", "vendor"]);
    git_in(&source, &["worktree", "add", "-q", "vendor/linked"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("vendor/linked is an untracked repository, which git will not remove"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn add_drops_worktree_registrations_from_a_submodule() {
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
    // A linked worktree outside the source, which the copy cannot carry.
    let linked = directory.path().join("linked");
    git_in(
        &source.join("vendor"),
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("a UTF-8 path"),
        ],
    );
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
        git_stdout(&bay.join("vendor"), &["worktree", "list"])
            .lines()
            .count(),
        1,
        "the copy kept a worktree registration that names a checkout outside the bay"
    );
}

#[test]
fn add_reports_an_untracked_repository_inside_the_source() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::create_dir_all(source.join("vendor")).expect("creates the vendor directory");
    fs::write(source.join("vendor/tracked.txt"), "v\n").expect("writes a tracked file");
    git_in(&source, &["add", "vendor/tracked.txt"]);
    git_in(&source, &["commit", "-m", "vendor"]);
    create_repo(&source.join("vendor/thing"));
    // The copied configuration would hide the leftover from a plain status.
    git_in(&source, &["config", "status.showUntrackedFiles", "no"]);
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
            "bay: copying {} into {}: the copy is not clean: vendor/thing is an untracked repository, which git will not remove; remove it from the source or ignore it; the directory was removed\n",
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
fn add_reports_an_untracked_repository_below_an_untracked_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::create_dir_all(source.join("vendor")).expect("creates the vendor directory");
    fs::write(source.join("vendor/tracked.txt"), "v\n").expect("writes a tracked file");
    git_in(&source, &["add", "vendor/tracked.txt"]);
    git_in(&source, &["commit", "-m", "vendor"]);
    create_repo(&source.join("vendor/sub/thing"));
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("vendor/sub/thing is an untracked repository, which git will not remove"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn add_ignores_a_hook_that_would_abort_the_copy() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    let hook = source.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("writes the hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("makes it executable");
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
    assert!(
        bay.join(".git/hooks/reference-transaction").exists(),
        "the copy lost the hooks it will run later"
    );
}

#[cfg(unix)]
#[test]
fn add_ignores_a_hook_that_would_abort_the_local_fetch() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    // Without this, fetch records the remote's head by itself and the copy's
    // own recording is not what the assertion below sees.
    git_in(&source, &["config", "fetch.followRemoteHEAD", "never"]);
    let hook = source.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("writes the hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("makes it executable");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let (_, stderr) = success_reporting(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));
    assert!(
        stderr.contains("has no remote"),
        "unexpected stderr: {stderr}"
    );

    // The fetch and the head it records run through the same suppression as
    // every other write the copy makes. An unsuppressed one is aborted by the
    // hook, and the head is then missing.
    assert_eq!(
        git_stdout(
            &bay,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/remotes/local/main"
            ]
        )
        .trim(),
        "refs/remotes/local/main"
    );
    assert_eq!(
        git_stdout(
            &bay,
            &["symbolic-ref", "--quiet", "refs/remotes/local/HEAD"]
        )
        .trim(),
        "refs/remotes/local/main"
    );
}

#[test]
fn add_by_name_does_not_warn_about_a_source_that_has_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/origin.git");
    git_in(&source, &["remote", "rename", "origin", "upstream"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    // A remote other than `origin` is still somewhere to push, so the project
    // gets neither the warning nor a fetch of the checkout it came from.
    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(
            &bay,
            &["for-each-ref", "--format=%(refname)", "refs/remotes/local"],
        ),
        ""
    );
}

#[test]
fn add_drops_worktree_registrations_from_the_copy() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    let linked = directory.path().join("linked");
    git_in(
        &source,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            linked.to_str().expect("a UTF-8 path"),
        ],
    );
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    let worktrees = git_stdout(&bay, &["worktree", "list"]);
    assert_eq!(
        worktrees.lines().count(),
        1,
        "the copy carries another checkout's worktree registrations: {worktrees}"
    );
    assert!(
        !worktrees.contains(linked.to_str().expect("a UTF-8 path")),
        "the copy names a checkout outside the bay: {worktrees}"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
}

#[test]
fn add_by_name_uses_the_branch_origin_head_names_when_it_exists_locally() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(&source, &["branch", "develop"]);
    git_in(
        &source,
        &[
            "update-ref",
            "refs/remotes/origin/develop",
            "refs/heads/develop",
        ],
    );
    git_in(
        &source,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/develop",
        ],
    );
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
        "develop",
        "the remote's recorded default lost to a local main"
    );
}

#[test]
fn add_by_name_prefers_main_over_master() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(&source, &["branch", "master"]);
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
}

#[test]
fn add_by_name_refuses_a_repository_mid_rebase() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    fs::create_dir_all(source.join(".git/rebase-merge")).expect("creates the marker directory");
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
            "bay: cannot copy {}: it is in the middle of an operation (rebase-merge); finish or stop it and retry\n",
            source.display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_ignores_a_bare_repository() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    fs::create_dir_all(&library).expect("creates the library");
    git_in(&library, &["init", "--bare", "repo"]);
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

#[cfg(unix)]
#[test]
fn add_by_name_ignores_a_checkout_whose_git_directory_is_a_symlink() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    let elsewhere = directory.path().join("elsewhere");
    fs::rename(source.join(".git"), &elsewhere).expect("moves the git directory");
    std::os::unix::fs::symlink(&elsewhere, source.join(".git")).expect("links the git directory");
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
fn add_by_name_ignores_a_directory_inside_a_checkout() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    fs::create_dir_all(library.join("repo")).expect("creates the directory");
    create_repo(&library);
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
fn add_by_name_fails_when_no_library_is_configured() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\n",
            workbays_root(directory.path()).display()
        ),
    );
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\": no project libraries are configured; add a [[project_library]] entry to {}\n",
            path.display()
        )
    );
}

#[test]
fn add_rejects_a_name_that_is_a_path() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "../escape", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: invalid project name \"../escape\": use the name of a directory in a project library, not a path or a URL\n"
    );
}

#[test]
fn status_reports_a_bay_named_on_the_command_line() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    // The working directory is outside the workbays root, so only the slug can
    // name the bay.
    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}
