use super::*;
use tempfile::TempDir;

fn manifest() -> Manifest {
    Manifest::new("2026-11-16T05:12:34Z".parse().expect("timestamp"))
}

#[test]
fn live_manifest_omits_the_archive_date() {
    let json = serde_json::to_string_pretty(&manifest()).expect("renders");

    assert_eq!(
        json,
        "{\n  \"version\": 1,\n  \"created_at\": \"2026-11-16T05:12:34Z\"\n}"
    );
}

#[test]
fn archived_manifest_records_the_archive_date() {
    let mut archived = manifest();
    archived.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));

    let json = serde_json::to_string(&archived).expect("renders");

    assert!(
        json.contains("\"archived_at\":\"2026-11-20T01:02:03Z\""),
        "{json}"
    );
}

#[test]
fn a_written_manifest_reads_back_unchanged() {
    let directory = TempDir::new().expect("temp dir");

    write(directory.path(), &manifest()).expect("writes");

    let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
    let read: Manifest = serde_json::from_str(&text).expect("parses");

    assert_eq!(read.version, VERSION);
    assert_eq!(
        read.created_at.to_string(),
        "2026-11-16T05:12:34Z".to_owned()
    );
    assert!(read.archived_at.is_none());
    assert!(text.ends_with('\n'));
}

#[test]
fn a_written_manifest_reads_back_through_the_reader() {
    let directory = TempDir::new().expect("temp dir");
    write(directory.path(), &manifest()).expect("writes");

    let parsed = read(directory.path()).expect("reads");

    assert_eq!(parsed.version, VERSION);
    assert_eq!(
        parsed.created_at.to_string(),
        "2026-11-16T05:12:34Z".to_owned()
    );
    assert!(parsed.archived_at.is_none());
}

#[test]
fn reading_names_the_manifest_that_is_missing() {
    let directory = TempDir::new().expect("temp dir");

    let error = read(directory.path()).expect_err("fails");

    assert!(
        matches!(error, Error::ReadManifest { path, .. } if path == directory.path().join(FILE_NAME))
    );
}

#[test]
fn reading_names_the_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    fs::write(directory.path().join(FILE_NAME), "not json").expect("writes");

    let error = read(directory.path()).expect_err("fails");

    assert!(
        matches!(error, Error::ParseManifest { path, .. } if path == directory.path().join(FILE_NAME))
    );
}

#[test]
fn a_manifest_this_binary_cannot_parse_names_its_later_version() {
    let directory = TempDir::new().expect("temp dir");
    fs::write(
        directory.path().join(FILE_NAME),
        "{\"version\": 2, \"started_at\": \"2026-11-16T05:12:34Z\"}",
    )
    .expect("writes");

    let error = read(directory.path()).expect_err("fails");

    assert!(
        matches!(error, Error::ManifestVersionAhead { version: 2, .. }),
        "a later manifest was reported as corrupt JSON"
    );
}

#[test]
fn a_manifest_this_binary_cannot_parse_but_that_is_not_ahead_is_corrupt() {
    let directory = TempDir::new().expect("temp dir");
    fs::write(
        directory.path().join(FILE_NAME),
        format!("{{\"version\": {VERSION}}}"),
    )
    .expect("writes");

    let error = read(directory.path()).expect_err("fails");

    assert!(matches!(error, Error::ParseManifest { .. }));
}

#[test]
fn writing_keeps_a_field_this_binary_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    fs::write(
        directory.path().join(FILE_NAME),
        format!(
            "{{\"version\": {VERSION}, \"created_at\": \"2026-11-16T05:12:34Z\", \"notes\": [\"handover\"]}}"
        ),
    )
    .expect("writes");

    let mut manifest = read(directory.path()).expect("reads");
    manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
    write(directory.path(), &manifest).expect("writes");

    let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parses");
    assert_eq!(value["notes"], serde_json::json!(["handover"]));
    assert_eq!(
        value["archived_at"],
        serde_json::json!("2026-11-20T01:02:03Z")
    );
}

#[test]
fn reading_tolerates_a_field_this_binary_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    fs::write(
        directory.path().join(FILE_NAME),
        format!(
            "{{\"version\": {VERSION}, \"created_at\": \"2026-11-16T05:12:34Z\", \"notes\": []}}"
        ),
    )
    .expect("writes");

    let manifest = read(directory.path()).expect("reads");

    assert_eq!(manifest.version, VERSION);
}

#[test]
fn writing_replaces_the_manifest_without_leaving_a_temporary_file() {
    let directory = TempDir::new().expect("temp dir");

    write(directory.path(), &manifest()).expect("writes");
    let mut archived = manifest();
    archived.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
    write(directory.path(), &archived).expect("replaces");

    let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
    assert!(
        text.contains("\"archived_at\": \"2026-11-20T01:02:03Z\""),
        "{text}"
    );
    assert!(!directory.path().join(TEMP_FILE_NAME).exists());
}

#[test]
fn writing_names_the_manifest_it_could_not_write() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("missing");

    let error = write(&bay, &manifest()).expect_err("fails");

    assert!(matches!(error, Error::WriteManifest { path, .. } if path == bay.join(FILE_NAME)));
}

#[test]
fn summary_is_trimmed_and_validated() {
    assert_eq!(
        validate_summary("  Retry failed imports  ").expect("valid"),
        "Retry failed imports"
    );

    let longest = "é".repeat(SUMMARY_MAX_CHARS);
    assert_eq!(validate_summary(&longest).expect("valid"), longest);

    let too_long = "a".repeat(SUMMARY_MAX_CHARS + 1);
    assert!(matches!(
        validate_summary(&too_long),
        Err(Error::SummaryTooLong { chars, limit })
            if chars == SUMMARY_MAX_CHARS + 1 && limit == SUMMARY_MAX_CHARS
    ));
    assert!(matches!(validate_summary("   "), Err(Error::SummaryEmpty)));
    for value in [
        "one\ntwo",
        "one\rtwo",
        "one\ttwo",
        "one\u{7}two",
        "one\u{2028}two",
        "one\u{2029}two",
    ] {
        assert!(
            matches!(validate_summary(value), Err(Error::SummaryControlCharacter)),
            "accepted {value:?}"
        );
    }
}

#[test]
fn description_is_trimmed_and_keeps_newlines_and_tabs() {
    assert_eq!(
        validate_description("  first line\n\tsecond line  ").expect("valid"),
        "first line\n\tsecond line"
    );
    assert!(matches!(
        validate_description("  \n\t "),
        Err(Error::DescriptionEmpty)
    ));
    for value in ["bad\u{7}", "bad\rcarriage"] {
        assert!(
            matches!(
                validate_description(value),
                Err(Error::DescriptionControlCharacter)
            ),
            "accepted {value:?}"
        );
    }
}

#[test]
fn manifest_fields_are_optional_and_round_trip() {
    let mut with_fields = manifest();
    with_fields.summary = Some("Retry failed imports".to_owned());
    with_fields.description = Some("First line\nSecond line".to_owned());
    let json = serde_json::to_string(&with_fields).expect("renders");
    assert!(
        json.contains("\"summary\":\"Retry failed imports\""),
        "{json}"
    );
    assert!(
        json.contains("\"description\":\"First line\\nSecond line\""),
        "{json}"
    );

    let directory = TempDir::new().expect("temp dir");
    write(directory.path(), &with_fields).expect("writes");
    let parsed = read(directory.path()).expect("reads");
    assert_eq!(parsed.summary.as_deref(), Some("Retry failed imports"));
    assert_eq!(
        parsed.description.as_deref(),
        Some("First line\nSecond line")
    );
}

#[test]
fn content_warnings_report_invalid_stored_values() {
    let bay = Path::new("/home/woba/workbays/fix-retry");
    let mut manifest = manifest();
    manifest.summary = Some("bad\nsummary".to_owned());
    manifest.description = Some("  ".to_owned());

    let warnings = content_warnings(bay, &manifest);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("summary contains a control character")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("description is empty")),
        "{warnings:?}"
    );

    manifest.summary = Some("one\u{2028}two".to_owned());
    manifest.description = Some("bad\u{7}".to_owned());
    let warnings = content_warnings(bay, &manifest);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("summary contains a control character")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("other than a newline or tab")),
        "{warnings:?}"
    );

    manifest.summary = Some("a".repeat(SUMMARY_MAX_CHARS + 1));
    manifest.description = Some("line\n".to_owned());
    let warnings = content_warnings(bay, &manifest);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("the limit is 180")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("description has surrounding whitespace")),
        "{warnings:?}"
    );

    manifest.summary = Some(format!("  {}  ", "a".repeat(SUMMARY_MAX_CHARS)));
    manifest.description = Some("  line  ".to_owned());
    let warnings = content_warnings(bay, &manifest);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("summary has surrounding whitespace")),
        "{warnings:?}"
    );
    assert!(
        !warnings
            .iter()
            .any(|warning| warning.contains("the limit is")),
        "trimmed summary length was judged on the untrimmed value: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("description has surrounding whitespace")),
        "{warnings:?}"
    );
}

#[test]
fn empty_stored_values_are_treated_as_unset() {
    let mut manifest = manifest();
    manifest.summary = Some("  ".to_owned());
    manifest.description = Some("".to_owned());

    assert!(stored_summary(&manifest).is_none());
    assert!(stored_description(&manifest).is_none());
}

#[test]
fn stored_values_are_read_trimmed() {
    let mut manifest = manifest();
    manifest.summary = Some("  Stored summary  ".to_owned());
    manifest.description = Some("  First line\nSecond line  ".to_owned());

    assert_eq!(stored_summary(&manifest), Some("Stored summary"));
    assert_eq!(
        stored_description(&manifest),
        Some("First line\nSecond line")
    );
}

#[test]
fn lock_file_is_created_and_left_in_place() {
    let directory = TempDir::new().expect("temp dir");
    let lock_path = directory.path().join(LOCK_FILE_NAME);

    let lock = Lock::acquire(directory.path()).expect("locks");
    assert!(lock_path.is_file(), "the lock file was not created");
    drop(lock);
    assert!(lock_path.is_file(), "the lock file was removed");
    Lock::acquire(directory.path()).expect("locks again");
}

#[test]
fn lock_contention_times_out_and_release_allows_retry() {
    let directory = TempDir::new().expect("temp dir");
    let held = Lock::acquire(directory.path()).expect("locks");

    let error = Lock::acquire_with(
        directory.path(),
        Duration::from_millis(30),
        Duration::from_millis(5),
    )
    .expect_err("must not acquire a held lock");

    assert!(
        matches!(error, Error::LockTimeout { ref path } if *path == directory.path().join(LOCK_FILE_NAME)),
        "unexpected error: {error:?}"
    );

    drop(held);
    Lock::acquire_with(
        directory.path(),
        Duration::from_millis(100),
        Duration::from_millis(5),
    )
    .expect("acquires after release");
}

#[test]
fn locking_a_missing_bay_reports_a_changed_path() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("missing");

    let error = Lock::acquire_with(&bay, Duration::from_millis(50), Duration::from_millis(5))
        .expect_err("must not lock a missing bay");

    assert!(
        matches!(error, Error::LockPathChanged { ref path } if *path == bay),
        "unexpected error: {error:?}"
    );
}

#[test]
fn waiter_fails_when_the_bay_moves_before_the_lock_is_released() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("bay");
    fs::create_dir(&bay).expect("creates bay");
    let moved = directory.path().join("moved");
    let held = Lock::acquire(&bay).expect("locks");

    let waiter_bay = bay.clone();
    let waiter = thread::spawn(move || {
        Lock::acquire_with(
            &waiter_bay,
            Duration::from_secs(2),
            Duration::from_millis(5),
        )
    });
    thread::sleep(Duration::from_millis(30));
    fs::rename(&bay, &moved).expect("moves bay");
    drop(held);

    let error = waiter
        .join()
        .expect("waiter does not panic")
        .expect_err("waiter must not enter the moved bay");
    assert!(
        matches!(error, Error::LockPathChanged { ref path } if *path == bay),
        "unexpected error: {error:?}"
    );
}
