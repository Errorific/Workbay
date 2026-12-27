use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn list_reports_no_bays_before_the_root_exists() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["list"]));

    assert_eq!(stdout, "No bays in ~/workbays\n");
    assert!(!workbays_root(directory.path()).exists());
}

#[test]
fn list_reports_no_archived_bays_before_the_archive_exists() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["list", "--archived"]));

    assert_eq!(stdout, "No archived bays in ~/workbays/.archive\n");
    assert!(!workbays_root(directory.path()).join(".archive").exists());
}

#[test]
fn list_fails_when_the_root_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::write(&root, "not a directory").expect("writes a file");

    let stderr = failure(&run_in(directory.path(), &["list"]));

    assert!(
        stderr.starts_with(&format!("bay: reading {}", root.display())),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_prints_the_bays_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "zebra"]));
    success(&run_in(directory.path(), &["create", "alpha"]));
    let root = workbays_root(directory.path());
    let alpha = manifest_field(&root.join("alpha"), "created_at");
    let zebra = manifest_field(&root.join("zebra"), "created_at");

    let stdout = success(&run_in(directory.path(), &["list", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "bays": [
                {
                    "path": root.join("alpha"),
                    "version": 1,
                    "slug": "alpha",
                    "created_at": alpha,
                },
                {
                    "path": root.join("zebra"),
                    "version": 1,
                    "slug": "zebra",
                    "created_at": zebra,
                },
            ],
        })
    );
}

#[test]
fn list_marks_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["create", "other"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let project = bay.join("project-x").join("src");
    fs::create_dir_all(&project).expect("creates the project directory");

    let stdout = success(&run_from(directory.path(), &project, &["list"]));

    assert!(
        stdout.contains("\n@ fix-retry "),
        "the current bay was not marked: {stdout}"
    );
    assert!(
        stdout.contains("\n  other "),
        "the other bay was marked: {stdout}"
    );
}

#[test]
fn list_archived_reports_the_name_restore_takes() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    let archived = only_archived(directory.path());
    let name = archived
        .file_name()
        .expect("the archive entry has a name")
        .to_string_lossy()
        .into_owned();
    let archived_at = manifest_field(&archived, "archived_at");

    let stdout = success(&run_in(directory.path(), &["list", "--archived"]));
    let live = success(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains(&format!("{name}  {}", &archived_at[..10])),
        "the archive row did not carry the restore name and date: {stdout}"
    );
    assert_eq!(
        stdout.lines().last(),
        Some("1 archived bay in ~/workbays/.archive")
    );
    assert_eq!(live, "No bays in ~/workbays\n");
}

#[test]
fn list_archived_prints_the_bays_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    let archived = only_archived(directory.path());
    let created_at = manifest_field(&archived, "created_at");
    let archived_at = manifest_field(&archived, "archived_at");

    let stdout = success(&run_in(directory.path(), &["list", "--archived", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "bays": [{
                "path": archived,
                "version": 1,
                "slug": "fix-retry",
                "created_at": created_at,
                "archived_at": archived_at,
            }],
        })
    );
}

#[test]
fn list_warns_about_a_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    fs::create_dir_all(workbays_root(directory.path()).join("stray"))
        .expect("creates the stray directory");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains("fix-retry"),
        "the bay was not listed: {stdout}"
    );
    assert!(
        stderr.contains("warning: no bay at")
            && stderr.contains("stray")
            && stderr.contains("the directory has no workbay.json manifest"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_warns_about_a_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("workbay.json"), "not json").expect("writes the manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert_eq!(stdout, "No bays in ~/workbays\n");
    assert!(
        stderr.contains("warning: parsing manifest"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_warns_about_a_live_bay_that_records_an_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        format!(
            "{{\"version\": 1, \"created_at\": \"{created_at}\", \"archived_at\": \"2026-11-20T01:02:03Z\"}}"
        ),
    )
    .expect("writes the manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains("fix-retry"),
        "the bay was not listed: {stdout}"
    );
    assert!(
        stderr.contains("is live, but its manifest records it as archived")
            && stderr.contains("close it again to repair it"),
        "unexpected stderr: {stderr}"
    );

    let (stdout, json_stderr) = success_reporting(&run_in(directory.path(), &["list", "--json"]));
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("the warnings spoiled the JSON on stdout");

    assert_eq!(
        value["bays"][0]["archived_at"],
        serde_json::json!("2026-11-20T01:02:03Z")
    );
    assert!(
        json_stderr.contains("is live, but its manifest records it as archived"),
        "unexpected stderr: {json_stderr}"
    );
}

#[test]
fn list_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let (_, project, _) = bay_with_project(directory.path());
    fs::write(project.join("dirty.txt"), "uncommitted\n").expect("writes a dirty file");
    let before = snapshot(directory.path());

    success(&run_in(directory.path(), &["list"]));
    success(&run_in(directory.path(), &["list", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay list changed the working tree"
    );
}

#[test]
fn list_archived_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let (_, project, _) = bay_with_project(directory.path());
    fs::write(project.join("dirty.txt"), "uncommitted\n").expect("writes a dirty file");
    success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force"],
    ));
    let before = snapshot(directory.path());

    success(&run_in(directory.path(), &["list"]));
    success(&run_in(directory.path(), &["list", "--json"]));
    success(&run_in(directory.path(), &["list", "--archived"]));
    success(&run_in(directory.path(), &["list", "--archived", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay list changed the working tree"
    );
}

#[test]
fn list_warns_about_an_archived_bay_that_records_no_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    let archived = only_archived(directory.path());
    let created_at = manifest_field(&archived, "created_at");
    fs::write(
        archived.join("workbay.json"),
        format!("{{\"version\": 1, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes the manifest");
    let name = archived
        .file_name()
        .expect("the archive entry has a name")
        .to_string_lossy()
        .into_owned();

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list", "--archived"]));

    assert!(
        stdout.contains(&format!("{name}  {:<10}  -\n", "-")),
        "the row did not report an unknown date and summary: {stdout}"
    );
    assert!(
        stderr.contains("is archived, but its manifest records no archive date"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_warns_about_a_manifest_version_it_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        format!("{{\"version\": 2, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes the manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains("fix-retry"),
        "the bay was not listed: {stdout}"
    );
    assert!(
        stderr.contains("was written as manifest version 2"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn projects_lists_checkouts_from_each_library_in_name_order() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo(&first.join("zebra"));
    create_repo(&first.join("gamma"));
    create_repo(&second.join("alpha"));
    write_library_config(directory.path(), &[&first, &second]);

    let stdout = success(&run_in(directory.path(), &["projects"]));

    assert_eq!(
        stdout,
        "  Name   Path\n  alpha  ~/second/alpha\n  gamma  ~/first/gamma\n  zebra  ~/first/zebra\n\n3 projects\n"
    );
}
