use super::*;

/// Creates an archived bay with a chosen archive date, or none.
fn archived_entry(root: &Path, name: &str, archived_at: Option<&str>) -> PathBuf {
    let path = root.join(ARCHIVE_DIRECTORY).join(name);
    fs::create_dir_all(&path).expect("creates the archive entry");
    let mut manifest = manifest();
    manifest.archived_at = archived_at.map(|at| at.parse().expect("a timestamp"));
    manifest::write(&path, &manifest).expect("writes the manifest");
    path
}

#[test]
fn prune_cutoff_subtracts_days_from_the_run_instant() {
    let now: Timestamp = "2026-12-20T12:00:00Z".parse().expect("timestamp");

    assert_eq!(prune_cutoff(now, 30).to_string(), "2026-11-20T12:00:00Z");
    assert_eq!(prune_cutoff(now, 1).to_string(), "2026-12-19T12:00:00Z");
    assert_eq!(prune_cutoff(now, u64::MAX), Timestamp::MIN);
}

#[test]
fn plan_prune_keeps_a_missing_archive_and_creates_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");

    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    assert!(plan.bays.is_empty());
    assert!(plan.warnings.is_empty());
    assert!(!root.join(ARCHIVE_DIRECTORY).exists());
}

#[test]
fn plan_prune_selects_only_bays_archived_before_the_cutoff() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-11-20T12:00:00Z".parse().expect("timestamp");
    let older = archived_entry(
        &root,
        "20261120T115959Z-older",
        Some("2026-11-20T11:59:59Z"),
    );
    let equal = archived_entry(
        &root,
        "20261120T120000Z-equal",
        Some("2026-11-20T12:00:00Z"),
    );
    let newer = archived_entry(
        &root,
        "20261120T120001Z-newer",
        Some("2026-11-20T12:00:01Z"),
    );

    let plan = plan_prune(&root, cutoff, 3, None).expect("plans");

    let names: Vec<&str> = plan
        .bays
        .iter()
        .map(|bay| bay.name.to_str().expect("a name"))
        .collect();
    assert_eq!(names, ["older"]);
    assert_eq!(plan.bays[0].path, older);
    assert!(equal.exists());
    assert!(newer.exists());
}

#[test]
fn plan_prune_ages_bays_by_the_manifest_not_the_directory_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    archived_entry(
        &root,
        "20200101T000000Z-old-stamp-recent-manifest",
        Some("2026-12-10T00:00:00Z"),
    );
    archived_entry(
        &root,
        "20261219T000000Z-recent-stamp-old-manifest",
        Some("2026-01-01T00:00:00Z"),
    );

    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    assert_eq!(plan.bays.len(), 1);
    assert_eq!(
        plan.bays[0].name.to_str().expect("a name"),
        "recent-stamp-old-manifest"
    );
}

#[test]
fn plan_prune_reports_and_keeps_entries_it_cannot_age() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archive = root.join(ARCHIVE_DIRECTORY);
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    fs::create_dir_all(archive.join("not-a-bay")).expect("creates a stray directory");
    fs::write(archive.join("loose-file"), "stray").expect("creates a stray file");
    let no_date = archived_entry(&root, "20200101T000000Z-no-date", None);
    let corrupt = archive.join("20200101T000000Z-corrupt");
    fs::create_dir_all(&corrupt).expect("creates the corrupt archive entry");
    fs::write(corrupt.join(manifest::FILE_NAME), "not json").expect("writes a bad manifest");

    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    assert!(plan.bays.is_empty());
    assert!(archive.join("not-a-bay").exists());
    assert!(archive.join("loose-file").exists());
    assert!(no_date.exists());
    assert!(corrupt.exists());
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("records no archive date")),
        "missing archive date was not reported: {:?}",
        plan.warnings
    );
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("parsing manifest")),
        "corrupt manifest was not reported: {:?}",
        plan.warnings
    );
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("no workbay.json manifest")),
        "non-bay directory was not reported: {:?}",
        plan.warnings
    );
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("loose-file")),
        "stray file was not reported: {:?}",
        plan.warnings
    );
}

#[cfg(unix)]
#[test]
fn plan_prune_reports_a_symlinked_entry_and_leaves_it_alone() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let target = archived_entry(
        directory.path(),
        "20200101T000000Z-outside",
        Some("2026-01-01T00:00:00Z"),
    );
    let link = root.join(ARCHIVE_DIRECTORY).join("linked");
    fs::create_dir_all(link.parent().expect("has parent")).expect("creates the archive");
    symlink(&target, &link).expect("creates the symlink");

    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    assert!(plan.bays.is_empty());
    assert!(link.symlink_metadata().is_ok());
    assert!(target.exists());
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("symbolic link")),
        "symlink was not reported: {:?}",
        plan.warnings
    );
}

#[test]
fn plan_prune_orders_candidates_by_archive_directory_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    archived_entry(
        &root,
        "20260102T000000Z-second",
        Some("2026-01-02T00:00:00Z"),
    );
    archived_entry(
        &root,
        "20260101T000000Z-first",
        Some("2026-01-01T00:00:00Z"),
    );

    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    let names: Vec<&str> = plan
        .bays
        .iter()
        .map(|bay| bay.name.to_str().expect("a name"))
        .collect();
    assert_eq!(names, ["first", "second"]);
}

#[test]
fn plan_prune_warns_when_the_working_directory_is_inside_a_candidate() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let bay = archived_entry(
        &root,
        "20260101T000000Z-fix-retry",
        Some("2026-01-01T00:00:00Z"),
    );
    let inside = bay.join("project").join("src");
    fs::create_dir_all(&inside).expect("creates a directory inside the bay");

    let plan = plan_prune(&root, cutoff, 30, Some(&inside)).expect("plans");

    assert!(
        plan.warnings.iter().any(|warning| warning
            .contains("the working directory is inside archived bay fix-retry")
            && warning.contains("pruning removes")),
        "working directory inside the candidate was not reported: {:?}",
        plan.warnings
    );
}

#[test]
fn execute_dry_run_reports_the_plan_without_removing_anything() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let old = archived_entry(&root, "20260101T000000Z-old", Some("2026-01-01T00:00:00Z"));
    let recent = archived_entry(
        &root,
        "20261219T000000Z-recent",
        Some("2026-12-19T00:00:00Z"),
    );
    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    let pruned = plan.execute(true).expect("reports");

    assert!(pruned.dry_run);
    assert_eq!(pruned.bays.len(), 1);
    assert_eq!(old, pruned.bays[0].path);
    assert!(old.exists());
    assert!(recent.exists());
}

#[test]
fn execute_removes_only_the_planned_bays() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let old = archived_entry(&root, "20260101T000000Z-old", Some("2026-01-01T00:00:00Z"));
    let recent = archived_entry(
        &root,
        "20261219T000000Z-recent",
        Some("2026-12-19T00:00:00Z"),
    );
    let stray = root.join(ARCHIVE_DIRECTORY).join("stray");
    fs::create_dir_all(&stray).expect("creates a stray directory");
    let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

    let pruned = plan.execute(false).expect("prunes");

    assert!(!pruned.dry_run);
    assert_eq!(pruned.bays.len(), 1);
    assert!(!old.exists());
    assert!(recent.exists());
    assert!(stray.exists());
    assert!(root.join(ARCHIVE_DIRECTORY).is_dir());
}

#[test]
fn execute_stops_at_the_first_failure_and_names_what_was_removed() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let first = archived_entry(
        &root,
        "20260101T000000Z-first",
        Some("2026-01-01T00:00:00Z"),
    );
    archived_entry(
        &root,
        "20260102T000000Z-second",
        Some("2026-01-02T00:00:00Z"),
    );
    let mut plan = plan_prune(&root, cutoff, 30, None).expect("plans");
    assert_eq!(plan.bays.len(), 2);
    let missing = root.join(ARCHIVE_DIRECTORY).join("missing");
    plan.bays[1].path = missing.clone();

    let error = plan.execute(false).expect_err("fails");

    assert!(!first.exists());
    match error {
        Error::RemoveArchivedBay { path, removed, .. } => {
            assert_eq!(path, missing);
            assert_eq!(removed, "20260101T000000Z-first");
        }
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn describe_reports_dry_run_and_real_prunes() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let old = archived_entry(
        &root,
        "20260101T000000Z-fix-retry",
        Some("2026-01-01T00:00:00Z"),
    );
    let archive = root.join(ARCHIVE_DIRECTORY);

    let dry = plan_prune(&root, cutoff, 30, None)
        .expect("plans")
        .execute(true)
        .expect("reports");
    assert_eq!(
        dry.describe(None),
        format!(
            "Would prune archived bay fix-retry at {}\nWould prune 1 archived bay older than 30 days from {}",
            old.display(),
            archive.display()
        )
    );

    let real = plan_prune(&root, cutoff, 30, None)
        .expect("plans")
        .execute(false)
        .expect("prunes");
    assert_eq!(
        real.describe(None),
        format!(
            "✓ Pruned archived bay fix-retry at {}\nPruned 1 archived bay older than 30 days from {}",
            old.display(),
            archive.display()
        )
    );
}

#[test]
fn describe_says_when_nothing_is_old_enough() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let pruned = plan_prune(&root, cutoff, 1, None)
        .expect("plans")
        .execute(true)
        .expect("reports");

    assert_eq!(
        pruned.describe(None),
        format!(
            "No archived bays older than 1 day in {}",
            root.join(ARCHIVE_DIRECTORY).display()
        )
    );
}

#[test]
fn json_reports_the_run_and_the_bays_it_selected() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
    let old = archived_entry(
        &root,
        "20260101T000000Z-fix-retry",
        Some("2026-01-01T00:00:00Z"),
    );
    let pruned = plan_prune(&root, cutoff, 30, None)
        .expect("plans")
        .execute(true)
        .expect("reports");

    let value: serde_json::Value =
        serde_json::from_str(&pruned.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value,
        serde_json::json!({
            "dry_run": true,
            "days": 30,
            "cutoff": "2026-12-01T00:00:00Z",
            "archive": root.join(ARCHIVE_DIRECTORY),
            "bays": [{
                "path": old,
                "version": manifest::VERSION,
                "slug": "fix-retry",
                "created_at": "2026-11-16T05:12:34Z",
                "archived_at": "2026-01-01T00:00:00Z",
            }],
            "warnings": [],
        })
    );
}
