use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn prune_removes_archived_bays_older_than_thirty_days_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let recent = write_archived_bay(directory.path(), "recent-bay", &timestamp_days_ago(10));
    let old_entry = old
        .file_name()
        .expect("an archive entry name")
        .to_string_lossy()
        .into_owned();

    let stdout = success(&run_in(directory.path(), &["prune"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Pruned archived bay old-bay at ~/workbays/.archive/{old_entry}\nPruned 1 archived bay older than 30 days from ~/workbays/.archive\n"
        )
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(recent.exists(), "the recent archive entry was removed");
}

#[test]
fn prune_uses_the_configured_retention_days() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\narchive_retention_days = 5\n",
            workbays_root(directory.path()).display()
        ),
    );
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(10));
    let recent = write_archived_bay(directory.path(), "recent-bay", &timestamp_days_ago(2));

    let stdout = success(&run_in(directory.path(), &["prune"]));

    assert!(stdout.contains("older than 5 days from ~/workbays/.archive"));
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(recent.exists(), "the recent archive entry was removed");
}

#[test]
fn prune_days_overrides_the_configured_retention_for_one_run() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\narchive_retention_days = 5\n",
            workbays_root(directory.path()).display()
        ),
    );
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(10));

    let stdout = success(&run_in(directory.path(), &["prune", "--days", "30"]));
    assert_eq!(
        stdout,
        "No archived bays older than 30 days in ~/workbays/.archive\n"
    );
    assert!(old.exists(), "a bay inside the override was removed");

    let stdout = success(&run_in(directory.path(), &["prune", "--days", "5"]));
    assert!(stdout.contains("Pruned 1 archived bay older than 5 days"));
    assert!(!old.exists(), "the old archive entry was left behind");
}

#[test]
fn prune_dry_run_reports_the_candidates_without_changing_anything() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let old_entry = old
        .file_name()
        .expect("an archive entry name")
        .to_string_lossy()
        .into_owned();
    let before = snapshot(directory.path());

    let stdout = success(&run_in(directory.path(), &["prune", "--dry-run"]));

    assert_eq!(
        stdout,
        format!(
            "Would prune archived bay old-bay at ~/workbays/.archive/{old_entry}\nWould prune 1 archived bay older than 30 days from ~/workbays/.archive\n"
        )
    );
    assert!(old.exists(), "the dry run removed the archive entry");
    assert_eq!(
        before,
        snapshot(directory.path()),
        "the dry run changed the filesystem"
    );
}

#[test]
fn prune_json_reports_the_run_and_the_selected_bays() {
    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let old = write_archived_bay(directory.path(), "old-bay", &archived_at);

    let stdout = success(&run_in(directory.path(), &["prune", "--dry-run", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value["dry_run"], serde_json::json!(true));
    assert_eq!(value["days"], serde_json::json!(30));
    let cutoff = value["cutoff"].as_str().expect("cutoff is a string");
    let parsed: jiff::Timestamp = cutoff.parse().expect("cutoff is a timestamp");
    assert_eq!(parsed.to_string(), cutoff);
    assert_eq!(
        value["archive"],
        serde_json::json!(workbays_root(directory.path()).join(".archive"))
    );
    assert_eq!(
        value["bays"],
        serde_json::json!([{
            "path": old,
            "version": 1,
            "slug": "old-bay",
            "created_at": "2026-01-01T00:00:00Z",
            "archived_at": archived_at,
        }])
    );
    assert_eq!(value["warnings"], serde_json::json!([]));
    assert!(old.exists(), "the dry run removed the archive entry");
}

#[test]
fn prune_requires_a_positive_number_of_days() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));

    let stderr = failure(&run_in(directory.path(), &["prune", "--days", "0"]));

    assert!(
        stderr.contains("number of days must be greater than zero"),
        "unexpected stderr: {stderr}"
    );
    assert!(old.exists(), "the refused run removed an archive entry");
}

#[test]
fn prune_rejects_a_negative_number_of_days() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));

    let stderr = failure(&run_in(directory.path(), &["prune", "--days=-1"]));

    assert!(
        stderr.contains("not a whole number of days"),
        "unexpected stderr: {stderr}"
    );
    assert!(old.exists(), "the refused run removed an archive entry");
}

#[test]
fn prune_warns_about_a_manifest_version_before_removing_it() {
    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let entry_name = format!("{}-old-bay", archive_stamp(&archived_at));
    let manifest = format!(
        "{{\"version\": 99, \"created_at\": \"2026-01-01T00:00:00Z\", \"archived_at\": \"{archived_at}\"}}"
    );
    let old = write_archived_entry(directory.path(), &entry_name, Some(&manifest));

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["prune"]));

    assert!(
        stdout.contains("✓ Pruned archived bay old-bay"),
        "unexpected stdout: {stdout}"
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(
        stderr.contains("manifest version 99") && stderr.contains("understands version 1"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn prune_json_reports_a_real_run_and_its_warnings() {
    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let old = write_archived_bay(directory.path(), "old-bay", &archived_at);
    let no_date = write_archived_entry(
        directory.path(),
        "20200101T000000Z-no-date",
        Some(r#"{"version": 1, "created_at": "2026-01-01T00:00:00Z"}"#),
    );

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["prune", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value["dry_run"], serde_json::json!(false));
    assert_eq!(value["days"], serde_json::json!(30));
    assert_eq!(
        value["bays"],
        serde_json::json!([{
            "path": old,
            "version": 1,
            "slug": "old-bay",
            "created_at": "2026-01-01T00:00:00Z",
            "archived_at": archived_at,
        }])
    );
    assert_eq!(value["warnings"].as_array().map(Vec::len), Some(1));
    assert!(
        value["warnings"][0]
            .as_str()
            .expect("a warning")
            .contains("records no archive date"),
        "unexpected warnings: {}",
        value["warnings"]
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(no_date.exists(), "the undated entry was removed");
    assert!(
        stderr.contains("records no archive date"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn prune_rejects_a_zero_configured_retention() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "archive_retention_days = 0\n");

    let stderr = failure(&run_in(directory.path(), &["prune"]));

    assert_eq!(
        stderr,
        "bay: archive_retention_days must be a positive number of days\n"
    );
}

#[test]
fn prune_reports_a_missing_archive_as_empty_without_creating_it() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["prune"]));

    assert_eq!(
        stdout,
        "No archived bays older than 30 days in ~/workbays/.archive\n"
    );
    assert!(!workbays_root(directory.path()).join(".archive").exists());
}

#[test]
fn prune_only_removes_bays_and_reports_what_it_cannot_use() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let no_date = write_archived_entry(
        directory.path(),
        "20200101T000000Z-no-date",
        Some(r#"{"version": 1, "created_at": "2026-01-01T00:00:00Z"}"#),
    );
    let corrupt = write_archived_entry(
        directory.path(),
        "20200101T000000Z-corrupt",
        Some("not json"),
    );
    let not_a_bay = write_archived_entry(directory.path(), "not-a-bay", None);

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["prune"]));

    assert!(
        stdout.contains("✓ Pruned archived bay old-bay")
            && stdout.contains("Pruned 1 archived bay older than 30 days"),
        "unexpected stdout: {stdout}"
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(no_date.exists(), "the undated entry was removed");
    assert!(corrupt.exists(), "the corrupt-manifest entry was removed");
    assert!(not_a_bay.exists(), "the non-bay directory was removed");
    assert!(
        stderr.contains("warning:") && stderr.contains("records no archive date"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("parsing manifest"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("no workbay.json manifest"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn prune_warns_when_the_shell_is_inside_a_candidate() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let inside = old.join("project").join("src");
    fs::create_dir_all(&inside).expect("creates a directory inside the archived bay");

    let (stdout, stderr) = success_reporting(&run_from(directory.path(), &inside, &["prune"]));

    assert!(
        stdout.contains("✓ Pruned archived bay old-bay"),
        "unexpected stdout: {stdout}"
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(
        stderr.contains("warning: the working directory is inside archived bay old-bay at")
            && stderr.contains("pruning removes the directory the shell holds"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn prune_aborts_when_it_cannot_remove_an_archived_bay() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let first = write_archived_bay(directory.path(), "first-bay", &archived_at);
    let second = write_archived_bay(directory.path(), "second-bay", &archived_at);
    let first_entry = first
        .file_name()
        .expect("an archive entry name")
        .to_string_lossy()
        .into_owned();
    fs::set_permissions(&second, fs::Permissions::from_mode(0o555))
        .expect("makes the second archived bay read-only");

    // A process that bypasses the permission, which includes root, would remove
    // the read-only directory too, so the test would fail for an unrelated reason.
    let probe = second.join("probe");
    if fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok()
    {
        let _ = fs::remove_file(&probe);
        fs::set_permissions(&second, fs::Permissions::from_mode(0o755))
            .expect("restores write permission");
        eprintln!("skipping: this process can write into a read-only directory");
        return;
    }

    let stderr = failure(&run_in(directory.path(), &["prune"]));

    fs::set_permissions(&second, fs::Permissions::from_mode(0o755))
        .expect("restores write permission");
    assert!(!first.exists(), "the first archive entry was left behind");
    assert!(second.exists(), "the failing archive entry was removed");
    assert!(
        stderr.contains(&format!("removing archived bay {}", second.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains(&format!("removed before the failure: {first_entry}")),
        "unexpected stderr: {stderr}"
    );
}
