use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn status_takes_the_bay_option_with_an_equals_sign() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay=fix-retry"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn optional_bay_commands_reject_a_positional_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    for arguments in [
        &["add", "repo", "fix-retry"][..],
        &["status", "fix-retry"][..],
        &["close", "fix-retry"][..],
    ] {
        let stderr = failure(&run_in(directory.path(), arguments));
        assert!(
            stderr.contains("unexpected argument 'fix-retry'"),
            "unexpected stderr for {arguments:?}: {stderr}"
        );
    }

    assert!(
        bay.is_dir(),
        "a rejected positional command changed the bay"
    );
}

#[test]
fn bay_option_is_not_global() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(directory.path(), &["--bay", "fix-retry", "status"]));

    assert!(
        stderr.contains("unexpected argument '--bay'"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        workbays_root(directory.path()).join("fix-retry").is_dir(),
        "the rejected command changed the bay"
    );
}

#[test]
fn status_reports_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn status_reports_the_bay_from_a_directory_inside_one_of_its_projects() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let nested = workbays_root(directory.path())
        .join("fix-retry")
        .join("project-x")
        .join("src");
    fs::create_dir_all(&nested).expect("creates the nested directory");
    let created_at = manifest_field(
        &workbays_root(directory.path()).join("fix-retry"),
        "created_at",
    );

    let stdout = success(&run_from(directory.path(), &nested, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn status_reports_a_bay_renamed_by_hand_under_its_directory_name() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let root = workbays_root(directory.path());
    let renamed = root.join("fix-retry-two");
    fs::rename(root.join("fix-retry"), &renamed).expect("renames the bay");
    let created_at = manifest_field(&renamed, "created_at");

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry-two"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry-two at ~/workbays/fix-retry-two, created {created_at}\n")
    );
}

#[test]
fn status_and_close_follow_a_directory_name_that_is_not_a_slug() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let root = workbays_root(directory.path());
    let renamed = root.join("My Bay");
    fs::rename(root.join("fix-retry"), &renamed).expect("renames the bay");
    let created_at = manifest_field(&renamed, "created_at");

    // The name is outside the slug grammar, so only the working directory can
    // name this bay.
    let (stdout, _) =
        success_reporting(&run_from(directory.path(), &renamed, &["status", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": &renamed,
            "version": 1,
            "slug": "My Bay",
            "created_at": &created_at,
            "status": "clean",
            "projects": [],
        })
    );

    let (stdout, stderr) =
        success_reporting(&run_from(directory.path(), &renamed, &["close", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    let archived = only_archived(directory.path());
    let archived_at = manifest_field(&archived, "archived_at");
    assert_eq!(
        archived.file_name().expect("a name"),
        format!("{}-My Bay", archive_stamp(&archived_at)).as_str()
    );
    assert_eq!(
        value,
        serde_json::json!({
            "path": &archived,
            "version": 1,
            "slug": "My Bay",
            "created_at": &created_at,
            "archived_at": &archived_at,
            "discarded": null,
            "warnings": [],
        })
    );
    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
}

#[test]
fn status_prints_the_bay_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_from(
        directory.path(),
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
            "projects": [],
        })
    );
}

#[test]
fn status_fails_for_a_bay_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");
    let bay = root.join("fix-retry");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    assert_eq!(stderr, format!("bay: no bay at {}\n", bay.display()));
}

#[test]
fn status_names_a_missing_workbays_root() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    let bay = root.join("fix-retry");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: workbays root {} is not a directory\n",
            bay.display(),
            root.display()
        )
    );
}

#[test]
fn status_fails_for_a_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let unknown = workbays_root(directory.path()).join("notes");
    fs::create_dir_all(&unknown).expect("creates the directory");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "notes"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: the directory has no workbay.json manifest\n",
            unknown.display()
        )
    );
}

#[test]
fn status_fails_outside_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());

    let stderr = failure(&run_from(directory.path(), directory.path(), &["status"]));

    // The working directory comes from the operating system with symlinks
    // resolved, so the message names the resolved form of the temporary
    // directory on platforms where it differs.
    let from = fs::canonicalize(directory.path()).expect("resolves the directory");
    assert_eq!(
        stderr,
        format!(
            "bay: no bay contains {}: bays live directly in {}\n",
            from.display(),
            root.display()
        )
    );
}

#[test]
fn status_fails_from_the_workbays_root_itself() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");

    let stderr = failure(&run_from(directory.path(), &root, &["status"]));

    let from = fs::canonicalize(&root).expect("resolves the root");
    assert_eq!(
        stderr,
        format!(
            "bay: no bay contains {}: bays live directly in {}\n",
            from.display(),
            root.display()
        )
    );
}

#[test]
fn status_rejects_an_invalid_slug() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "Fix-Retry"],
    ));

    assert_eq!(
        stderr,
        "bay: invalid slug \"Fix-Retry\": use lowercase letters, digits and hyphens, starting and ending with a letter or digit, at most 64 characters\n"
    );
}

#[test]
fn status_names_the_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = bay.join("workbay.json");
    fs::write(&manifest, "not json").expect("writes a broken manifest");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    // The wording after the path comes from the pinned JSON parser rather than
    // from bay, so the assertion stops at the prefix that bay controls.
    assert!(
        stderr.starts_with(&format!("bay: parsing manifest {}: ", manifest.display())),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn status_warns_about_a_manifest_version_it_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    let manifest = bay.join("workbay.json");
    fs::write(
        &manifest,
        format!("{{\"version\": 2, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes a newer manifest");

    let (stdout, stderr) = success_reporting(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
    assert_eq!(
        stderr,
        format!(
            "warning: {} was written as manifest version 2; this version of bay understands version 1\n",
            manifest.display()
        )
    );
}

#[test]
fn status_refuses_a_manifest_from_a_later_version() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = bay.join("workbay.json");
    fs::write(
        &manifest,
        "{\"version\": 2, \"started_at\": \"2026-11-16T05:12:34Z\"}",
    )
    .expect("writes a manifest this binary cannot read");

    let stderr = failure(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stderr,
        format!(
            "bay: manifest {} is version 2, and this version of bay reads up to version 1\n",
            manifest.display()
        )
    );
}

#[test]
fn status_reports_an_archived_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    let archived_at = "2026-11-20T01:02:03Z";
    fs::write(
        bay.join("workbay.json"),
        format!(
            "{{\"version\": 1, \"created_at\": \"{created_at}\", \"archived_at\": \"{archived_at}\"}}"
        ),
    )
    .expect("writes an archived manifest");

    let (stdout, _) = success_reporting(&run_from(directory.path(), &bay, &["status"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}, archived {archived_at}\n"
        )
    );

    let (stdout, _) = success_reporting(&run_from(directory.path(), &bay, &["status", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["archived_at"], serde_json::json!(archived_at));
}

#[cfg(unix)]
#[test]
fn status_fails_for_a_symbolic_link_in_the_root() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    let real = directory.path().join("elsewhere").join("fix-retry");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    fs::create_dir_all(real.parent().expect("has a parent")).expect("creates the directory");
    fs::rename(root.join("fix-retry"), &real).expect("moves the bay out of the root");
    let link = root.join("fix-retry");
    symlink(&real, &link).expect("links the bay");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: it is a symbolic link, and a bay is a real directory\n",
            link.display()
        )
    );
}

#[test]
fn status_writes_nothing_into_a_bay_with_no_projects() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let before = snapshot(directory.path());

    // A project is where the writes can happen: git refreshes its own index
    // cache, and testing a branch for containment leaves unreferenced objects.
    // What bay itself must not do is change a reference or the manifest, which
    // `status_does_not_change_a_project` covers.
    success(&run_from(directory.path(), &bay, &["status"]));
    success(&run_from(directory.path(), &bay, &["status", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay status changed the working tree"
    );
}

#[test]
fn status_does_not_change_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());

    // An unpushed branch makes the check do everything it can, including the
    // merge that decides whether the branch is already in the remote. A stash
    // makes it read `refs/stash`, which is the other way a reference could be
    // moved by accident.
    fs::write(project.join("README.md"), "stashed\n").expect("writes a file");
    git_in(&project, &["stash", "push", "--quiet", "-m", "a stash"]);
    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "wip\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "wip work"]);
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");
    let refs = git_stdout(
        &project,
        &["for-each-ref", "--format=%(refname) %(objectname)"],
    );

    success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        refs,
        git_stdout(
            &project,
            &["for-each-ref", "--format=%(refname) %(objectname)"]
        ),
        "bay status moved a reference"
    );
    assert_eq!(
        manifest,
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        "bay status rewrote the manifest"
    );
}

#[test]
fn status_fails_without_a_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: workbays_root uses ~ but HOME is not set to an absolute path\n"
    );
}
