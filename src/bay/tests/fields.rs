use super::*;

#[test]
fn create_records_summary_and_description_and_creates_the_lock_file() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let created = create(
        &root,
        &slug("fix-retry"),
        Some("Retry failed imports"),
        Some("First line\nSecond line"),
    )
    .expect("creates");

    assert_eq!(
        created.manifest.summary.as_deref(),
        Some("Retry failed imports")
    );
    assert_eq!(
        created.manifest.description.as_deref(),
        Some("First line\nSecond line")
    );
    assert!(created.path.join(manifest::LOCK_FILE_NAME).is_file());
    let read = manifest::read(&created.path).expect("reads");
    assert_eq!(read.summary.as_deref(), Some("Retry failed imports"));
    assert_eq!(read.description.as_deref(), Some("First line\nSecond line"));
}

#[test]
fn setting_and_clearing_fields_preserves_the_other_and_unknown_fields() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let mut manifest = manifest::read(&bay).expect("reads");
    manifest
        .unknown
        .insert("notes".to_owned(), serde_json::json!(["handover"]));
    manifest::write(&bay, &manifest).expect("writes");
    assert!(!bay.join(manifest::LOCK_FILE_NAME).exists());

    let details = set_summary(&bay, "Retry failed imports").expect("sets summary");
    assert_eq!(details.summary(), Some("Retry failed imports"));
    assert!(bay.join(manifest::LOCK_FILE_NAME).is_file());

    let details = set_description(&bay, "Long prose").expect("sets description");
    assert_eq!(details.summary(), Some("Retry failed imports"));
    assert_eq!(details.description(), Some("Long prose"));

    let details = clear_summary(&bay).expect("clears summary");
    assert_eq!(details.summary(), None);
    assert_eq!(details.description(), Some("Long prose"));

    let read = manifest::read(&bay).expect("reads");
    assert_eq!(read.summary, None);
    assert_eq!(read.description.as_deref(), Some("Long prose"));
    assert_eq!(read.unknown["notes"], serde_json::json!(["handover"]));

    let details = clear_description(&bay).expect("clears description");
    assert_eq!(details.description(), None);
}

#[test]
fn close_and_restore_keep_summary_and_description() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    set_summary(&bay, "Retry failed imports").expect("sets summary");
    set_description(&bay, "Long prose").expect("sets description");

    let archived = close(&root, &bay, false).expect("archives");
    assert_eq!(
        archived.manifest.summary.as_deref(),
        Some("Retry failed imports")
    );
    assert_eq!(archived.manifest.description.as_deref(), Some("Long prose"));
    assert!(archived.path.join(manifest::LOCK_FILE_NAME).is_file());

    let name = archive_name(
        archived
            .path
            .file_name()
            .expect("archive entry has a name")
            .to_str()
            .expect("name is UTF-8"),
    );
    let restored = restore(&root, &name).expect("restores");
    assert_eq!(
        restored.manifest.summary.as_deref(),
        Some("Retry failed imports")
    );
    assert_eq!(restored.manifest.description.as_deref(), Some("Long prose"));
    assert!(
        restored.path.join(manifest::LOCK_FILE_NAME).is_file(),
        "the lock file did not move back with the restored bay"
    );
}

#[test]
fn close_and_restore_of_a_lockless_bay_preserve_fields_and_move_the_lock() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let mut manifest = manifest::read(&bay).expect("reads");
    manifest.summary = Some("Retry failed imports".to_owned());
    manifest.description = Some("Long prose".to_owned());
    manifest
        .unknown
        .insert("notes".to_owned(), serde_json::json!(["handover"]));
    manifest::write(&bay, &manifest).expect("writes");
    assert!(!bay.join(manifest::LOCK_FILE_NAME).exists());

    let archived = close(&root, &bay, false).expect("archives");
    assert!(archived.path.join(manifest::LOCK_FILE_NAME).is_file());
    assert_eq!(
        archived.manifest.summary.as_deref(),
        Some("Retry failed imports")
    );
    assert_eq!(archived.manifest.description.as_deref(), Some("Long prose"));
    assert_eq!(
        archived.manifest.unknown["notes"],
        serde_json::json!(["handover"])
    );

    let name = archive_name(
        archived
            .path
            .file_name()
            .expect("archive entry has a name")
            .to_str()
            .expect("name is UTF-8"),
    );
    let restored = restore(&root, &name).expect("restores");
    assert!(restored.path.join(manifest::LOCK_FILE_NAME).is_file());
    assert_eq!(
        restored.manifest.summary.as_deref(),
        Some("Retry failed imports")
    );
    assert_eq!(restored.manifest.description.as_deref(), Some("Long prose"));
    assert_eq!(
        restored.manifest.unknown["notes"],
        serde_json::json!(["handover"])
    );
}

#[test]
fn close_keeps_descriptions_updated_after_the_status_check() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let status = status(&bay).expect("checks the bay");
    assert!(status.manifest.summary.is_none());
    assert!(status.manifest.description.is_none());

    set_summary(&bay, "Updated summary").expect("sets summary");
    set_description(&bay, "Updated\nDescription").expect("sets description");

    let archived = close_from_status(&root, status, false, now_to_the_second())
        .expect("archives from the stale status");
    assert_eq!(
        archived.manifest.summary.as_deref(),
        Some("Updated summary")
    );
    assert_eq!(
        archived.manifest.description.as_deref(),
        Some("Updated\nDescription")
    );
    let read = manifest::read(&archived.path).expect("reads archived manifest");
    assert_eq!(read.summary.as_deref(), Some("Updated summary"));
    assert_eq!(read.description.as_deref(), Some("Updated\nDescription"));
}

#[test]
fn concurrent_field_updates_preserve_both_fields() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);

    for round in 0..10 {
        assert_concurrent_update_round(&bay, round);
    }
}

fn assert_concurrent_update_round(bay: &Path, round: usize) {
    let summary = format!("Summary {round}");
    let description = format!("Description {round}");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let summary_ref = &summary;
    let description_ref = &description;
    std::thread::scope(|scope| {
        let summary_barrier = std::sync::Arc::clone(&barrier);
        let description_barrier = std::sync::Arc::clone(&barrier);
        let summary_writer = scope.spawn(move || {
            summary_barrier.wait();
            set_summary(bay, summary_ref).expect("sets summary");
        });
        let description_writer = scope.spawn(move || {
            description_barrier.wait();
            set_description(bay, description_ref).expect("sets description");
        });
        barrier.wait();
        summary_writer
            .join()
            .expect("summary writer does not panic");
        description_writer
            .join()
            .expect("description writer does not panic");
    });

    let read = manifest::read(bay).expect("reads");
    assert_eq!(read.summary.as_deref(), Some(summary.as_str()));
    assert_eq!(read.description.as_deref(), Some(description.as_str()));
}

#[test]
fn public_mutations_validate_and_trim_descriptions() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);

    let error = set_summary(&bay, "line\nbreak").expect_err("rejects summary break");
    assert!(matches!(error, Error::SummaryControlCharacter));
    let error = set_description(&bay, "bad\u{7}").expect_err("rejects description control");
    assert!(matches!(error, Error::DescriptionControlCharacter));
    assert!(
        !bay.join(manifest::LOCK_FILE_NAME).exists(),
        "an invalid set created a lock file"
    );

    let details = set_summary(&bay, "  Trimmed summary  ").expect("sets summary");
    assert_eq!(details.summary(), Some("Trimmed summary"));
    assert_eq!(
        manifest::read(&bay).expect("reads").summary.as_deref(),
        Some("Trimmed summary")
    );

    let new_root = directory.path().join("other-workbays");
    let error = create(&new_root, &slug("bad-summary"), Some("bad\nline"), None)
        .expect_err("rejects summary");
    assert!(matches!(error, Error::SummaryControlCharacter));
    let error = create(&new_root, &slug("bad-description"), None, Some("bad\u{7}"))
        .expect_err("rejects description");
    assert!(matches!(error, Error::DescriptionControlCharacter));
    assert!(!new_root.exists(), "invalid create left the root behind");

    let created = create(
        &new_root,
        &slug("fix-retry"),
        Some("  Summary  "),
        Some("  Description  "),
    )
    .expect("creates");
    assert_eq!(created.manifest.summary.as_deref(), Some("Summary"));
    assert_eq!(created.manifest.description.as_deref(), Some("Description"));
}

#[test]
fn list_summary_falls_back_to_the_description_first_line_and_truncates() {
    let mut manifest = manifest();
    assert_eq!(list_summary(&manifest), "-");

    manifest.description = Some("First line\nSecond line".to_owned());
    assert_eq!(list_summary(&manifest), "First line");

    manifest.summary = Some("  Stored summary  ".to_owned());
    assert_eq!(list_summary(&manifest), "Stored summary");

    manifest.summary = Some("a".repeat(60));
    assert_eq!(list_summary(&manifest), "a".repeat(60));

    manifest.summary = Some("a".repeat(61));
    let summary = list_summary(&manifest);
    assert_eq!(summary.chars().count(), 60);
    assert!(summary.ends_with("..."), "{summary}");

    manifest.summary = Some("one\u{2028}two".to_owned());
    assert_eq!(list_summary(&manifest), "one");

    manifest.summary = None;
    manifest.description = Some("one\u{2029}two".to_owned());
    assert_eq!(list_summary(&manifest), "one");
}

#[test]
fn json_reports_summary_and_description_and_omits_them_when_unset() {
    let mut manifest = manifest();
    let unset = bay_view(
        Path::new("/home/woba/workbays/fix-retry"),
        OsStr::new("fix-retry"),
        &manifest,
    );
    let unset = serde_json::to_value(&unset).expect("renders");
    assert!(unset.get("summary").is_none());
    assert!(unset.get("description").is_none());

    manifest.summary = Some("Retry failed imports".to_owned());
    manifest.description = Some("Long prose".to_owned());
    let set = bay_view(
        Path::new("/home/woba/workbays/fix-retry"),
        OsStr::new("fix-retry"),
        &manifest,
    );
    let set = serde_json::to_value(&set).expect("renders");
    assert_eq!(set["summary"], serde_json::json!("Retry failed imports"));
    assert_eq!(set["description"], serde_json::json!("Long prose"));
}
