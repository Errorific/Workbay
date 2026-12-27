use super::*;

#[test]
fn archive_stamp_is_compact_and_ordered() {
    let early: Timestamp = "2026-11-16T05:12:34Z".parse().expect("timestamp");
    let late: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");

    assert_eq!(archive_stamp(early), "20261116T051234Z");
    assert!(
        archive_stamp(early) < archive_stamp(late),
        "the archive date does not sort chronologically"
    );
}

#[test]
fn close_moves_the_bay_into_the_archive() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    fs::write(bay.join("notes.md"), "scratch").expect("writes a file");
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

    let archived = close_at(&root, &bay, false, at).expect("archives");

    assert_eq!(
        archived.path,
        root.join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry")
    );
    assert!(!bay.exists(), "the bay was left in the root");
    assert_eq!(
        fs::read_to_string(archived.path.join("notes.md")).expect("reads"),
        "scratch"
    );
    assert_eq!(
        manifest::read(&archived.path).expect("reads").archived_at,
        Some(at)
    );
}

#[test]
fn close_records_the_archive_date_in_the_manifest_and_the_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);

    let archived = close(&root, &bay, false).expect("archives");

    let archived_at = archived
        .manifest
        .archived_at
        .expect("the manifest records the archive date");
    assert_eq!(
        archived.path.file_name().expect("a name"),
        format!("{}-fix-retry", archive_stamp(archived_at)).as_str()
    );
    assert_eq!(
        manifest::read(&archived.path).expect("reads").archived_at,
        Some(archived_at)
    );
}

#[test]
fn close_names_the_archive_after_the_bay_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let renamed = root.join("fix-retry-two");
    fs::rename(&bay, &renamed).expect("renames the bay");
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

    let archived = close_at(&root, &renamed, false, at).expect("archives");

    assert_eq!(
        archived.path.file_name().expect("a name"),
        "20261120T010203Z-fix-retry-two"
    );
    assert_eq!(archived.name, OsString::from("fix-retry-two"));
}

#[test]
fn close_names_the_archive_directory_it_cannot_create() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    fs::write(root.join(ARCHIVE_DIRECTORY), "not a directory").expect("writes a file");
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

    let error = close_at(&root, &bay, false, at).expect_err("fails");

    assert!(
        matches!(error, Error::CreateArchive { path, .. } if path == root.join(ARCHIVE_DIRECTORY))
    );
    assert!(bay.is_dir(), "a failed close moved the bay");
}

#[test]
fn close_uses_a_directory_name_that_is_not_a_slug() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("My Bay");
    write_bay(&bay);
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");
    let archive = root.join(ARCHIVE_DIRECTORY);

    let archived = close_at(&root, &bay, false, at).expect("archives");

    assert_eq!(
        archived.path.file_name().expect("a name"),
        "20261120T010203Z-My Bay"
    );
    assert_eq!(archived.path.parent(), Some(archive.as_path()));
    assert_eq!(archived.name, OsString::from("My Bay"));
}

#[test]
fn close_reports_an_archive_name_the_filesystem_cannot_hold() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    // The archive name is the stamp and the bay's directory name, so this
    // bay's directory name is long enough to push it past the limit a
    // filesystem gives a directory entry. That is rejected while the
    // destination is checked, before the manifest is touched.
    let bay = root.join("a".repeat(250));
    write_bay(&bay);
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

    let error = close_at(&root, &bay, false, at).expect_err("fails");

    assert!(matches!(error, Error::ReadArchiveDestination { .. }));
    assert_eq!(
        manifest::read(&bay).expect("reads").archived_at,
        None,
        "the manifest was stamped before the archive name was checked"
    );
}

#[test]
fn close_refuses_a_destination_that_already_exists() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");
    let occupied = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261120T010203Z-fix-retry");
    fs::create_dir_all(&occupied).expect("creates the occupied archive entry");

    let error = close_at(&root, &bay, false, at).expect_err("refuses");

    assert!(matches!(error, Error::ArchiveOccupied { path } if path == occupied));
    assert!(
        bay.join(manifest::FILE_NAME).is_file(),
        "a refused close moved the bay"
    );
    assert_eq!(
        manifest::read(&bay).expect("reads").archived_at,
        None,
        "a refused close recorded an archive date"
    );
}

#[test]
fn a_bay_is_archived_only_once() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

    close_at(&root, &bay, false, at).expect("archives");
    let error = close_at(&root, &bay, false, at).expect_err("refuses the second close");

    assert!(matches!(error, Error::BayNotFound { path } if path == bay));
}

#[test]
fn an_archive_name_strips_its_date() {
    assert_eq!(
        archive_name("20261120T010203Z-fix-retry").live_name(),
        "fix-retry"
    );
    assert_eq!(
        archive_name("20261120T010203Z-My Bay").live_name(),
        "My Bay"
    );
}

#[test]
fn an_archive_name_without_a_date_is_used_whole() {
    assert_eq!(archive_name("fix-retry").live_name(), "fix-retry");
}

#[test]
fn an_archive_name_only_strips_a_date_it_recognises() {
    for value in [
        "2026112-fix-retry",
        "20261120T010203-fix-retry",
        "2026112XT010203Z-fix-retry",
        "fix-retry-20261120T010203Z",
    ] {
        assert_eq!(archive_name(value).live_name(), value);
    }
}

#[test]
fn rejects_archive_names_that_are_not_a_single_directory_name() {
    for value in [
        "",
        ".",
        "..",
        "a/b",
        "../escape",
        "/absolute",
        "20261120T010203Z-",
        "20261120T010203Z-..",
        "20261120T010203Z-a/b",
        "fix-retry/",
        "20261120T010203Z-fix-retry/",
        "fix-retry/.",
    ] {
        assert!(
            ArchiveName::parse(value).is_err(),
            "accepted {value:?} as an archive name"
        );
    }
}

#[test]
fn restore_moves_the_bay_back_into_the_root() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = write_archived(&root, "20261120T010203Z-fix-retry");
    fs::write(archived.join("notes.md"), "scratch").expect("writes a file");

    let restored =
        restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect("restores the bay");

    assert_eq!(restored.path, root.join("fix-retry"));
    assert_eq!(restored.name, OsString::from("fix-retry"));
    assert!(!archived.exists(), "the archive entry was left behind");
    assert_eq!(
        fs::read_to_string(restored.path.join("notes.md")).expect("reads"),
        "scratch"
    );
}

#[test]
fn restore_makes_the_manifest_live_again() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_archived(&root, "20261120T010203Z-fix-retry");

    let restored =
        restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect("restores the bay");

    assert!(restored.manifest.archived_at.is_none());
    assert!(
        manifest::read(&restored.path)
            .expect("reads")
            .archived_at
            .is_none(),
        "the restored bay still records an archive date"
    );
}

#[test]
fn restore_refuses_a_name_the_root_already_holds() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = write_archived(&root, "20261120T010203Z-fix-retry");
    write_bay(&root.join("fix-retry"));

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("refuses to restore over another bay");

    assert!(matches!(error, Error::RestoreOccupied { path } if path == root.join("fix-retry")));
    assert!(archived.is_dir(), "a refused restore moved the bay");
    assert!(
        !archived.join(manifest::LOCK_FILE_NAME).exists(),
        "a refused restore created a lock file in the archive"
    );
    assert_eq!(
        manifest::read(&archived).expect("reads").archived_at,
        archived_manifest().archived_at,
        "a refused restore made the archived bay live"
    );
}

#[test]
fn restore_refuses_a_file_where_the_bay_belongs() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_archived(&root, "20261120T010203Z-fix-retry");
    fs::write(root.join("fix-retry"), "not a directory").expect("writes a file");

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("refuses to restore over a file");

    assert!(matches!(error, Error::RestoreOccupied { path } if path == root.join("fix-retry")));
}

#[test]
fn restore_uses_a_directory_name_that_is_not_a_slug() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_archived(&root, "20261120T010203Z-My Bay");

    let restored =
        restore(&root, &archive_name("20261120T010203Z-My Bay")).expect("restores the bay");

    assert_eq!(restored.path, root.join("My Bay"));
    assert_eq!(restored.name, OsString::from("My Bay"));
}

#[test]
fn restore_of_an_entry_without_an_archive_date_keeps_its_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_archived(&root, "fix-retry");

    let restored = restore(&root, &archive_name("fix-retry")).expect("restores the bay");

    assert_eq!(restored.path, root.join("fix-retry"));
}

#[test]
fn restore_refuses_an_empty_directory_where_the_bay_belongs() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = write_archived(&root, "20261120T010203Z-fix-retry");
    // A rename replaces an empty directory without complaint, which is why
    // the destination is checked before the move.
    fs::create_dir(root.join("fix-retry")).expect("creates an empty directory");

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("refuses to restore over an empty directory");

    assert!(matches!(error, Error::RestoreOccupied { path } if path == root.join("fix-retry")));
    assert!(archived.is_dir(), "a refused restore moved the bay");
}

#[test]
fn restore_clears_an_archive_date_that_is_already_absent() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261120T010203Z-fix-retry");
    fs::create_dir_all(&archived).expect("creates the archive entry");
    // What a restore that failed at the rename leaves behind.
    manifest::write(&archived, &manifest()).expect("writes a live manifest");

    let restored =
        restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect("restores the entry");

    assert_eq!(restored.path, root.join("fix-retry"));
    assert!(
        manifest::read(&restored.path)
            .expect("reads")
            .archived_at
            .is_none()
    );
}

#[test]
fn restore_names_the_root_when_it_is_missing() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let entry = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261120T010203Z-fix-retry");

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("reports the missing root");

    assert!(
        matches!(error, Error::WorkbaysRootNotDirectory { path, root: reported }
            if path == entry && reported == root),
        "a missing root was reported as a missing bay"
    );
}

#[test]
fn restore_reports_a_root_that_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::write(&root, "not a directory").expect("writes a file");

    let error =
        restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect_err("reports the root");

    assert!(
        matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
    );
}

#[cfg(unix)]
#[test]
fn restore_reports_a_root_below_a_file() {
    let directory = TempDir::new().expect("temp dir");
    let blocker = directory.path().join("blocker");
    fs::write(&blocker, "not a directory").expect("writes a file");
    let root = blocker.join("workbays");

    let error =
        restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect_err("reports the root");

    assert!(
        matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
    );
}

#[test]
fn restore_reports_an_archive_entry_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(root.join(ARCHIVE_DIRECTORY)).expect("creates the archive");
    let missing = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261120T010203Z-fix-retry");

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("reports the missing entry");

    assert!(matches!(error, Error::BayNotFound { path } if path == missing));
}

#[test]
fn restore_reports_an_archive_entry_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let not_a_bay = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261120T010203Z-fix-retry");
    fs::create_dir_all(&not_a_bay).expect("creates the directory");

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("reports an entry that is not a bay");

    assert!(matches!(error, Error::NotABay { path } if path == not_a_bay));
}

#[cfg(unix)]
#[test]
fn restore_refuses_a_symbolic_link_in_the_archive() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let real = directory.path().join("elsewhere");
    write_bay(&real);
    let archive = root.join(ARCHIVE_DIRECTORY);
    fs::create_dir_all(&archive).expect("creates the archive");
    let link = archive.join("20261120T010203Z-fix-retry");
    symlink(&real, &link).expect("links the bay");

    let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
        .expect_err("refuses to restore a link");

    assert!(matches!(error, Error::BayIsSymbolicLink { path } if path == link));
}

#[test]
fn describes_the_restored_bay_with_an_abbreviated_path() {
    let restored = Restored {
        path: PathBuf::from("/home/woba/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: manifest(),
    };

    assert_eq!(
        restored.describe(Some(OsString::from("/home/woba"))),
        "✓ Restored bay fix-retry to ~/workbays/fix-retry"
    );
}

#[test]
fn json_names_the_restored_bay_without_an_archive_date() {
    let restored = Restored {
        path: PathBuf::from("/home/woba/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: manifest(),
    };

    let value: serde_json::Value =
        serde_json::from_str(&restored.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value,
        serde_json::json!({
            "path": "/home/woba/workbays/fix-retry",
            "version": manifest::VERSION,
            "slug": "fix-retry",
            "created_at": "2026-11-16T05:12:34Z",
        })
    );
}

#[test]
fn contains_recognises_a_bay_and_the_directories_below_it() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let nested = bay.join("project-x").join("src");
    fs::create_dir_all(&nested).expect("creates the nested directory");
    let sibling = root.join("fix-retry-two");
    write_bay(&sibling);

    assert!(contains(&bay, &bay));
    assert!(contains(&bay, &nested));
    assert!(!contains(&bay, &sibling));
    assert!(!contains(&bay, &root));
}

#[test]
fn describes_the_archived_bay_with_an_abbreviated_path() {
    let archived = Archived {
        path: PathBuf::from("/home/woba/workbays/.archive/20261120T010203Z-fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: archived_manifest(),
        discarded: None,
        warnings: Vec::new(),
    };

    assert_eq!(
        archived.describe(Some(OsString::from("/home/woba"))),
        "✓ Archived bay fix-retry to ~/workbays/.archive/20261120T010203Z-fix-retry"
    );
}

#[test]
fn json_names_the_archive_and_the_manifest_written_to_it() {
    let archived = Archived {
        path: PathBuf::from("/home/woba/workbays/.archive/20261120T010203Z-fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: archived_manifest(),
        discarded: None,
        warnings: Vec::new(),
    };

    let value: serde_json::Value =
        serde_json::from_str(&archived.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value,
        serde_json::json!({
            "path": "/home/woba/workbays/.archive/20261120T010203Z-fix-retry",
            "version": manifest::VERSION,
            "slug": "fix-retry",
            "created_at": "2026-11-16T05:12:34Z",
            "archived_at": "2026-11-20T01:02:03Z",
            "discarded": null,
            "warnings": [],
        })
    );
}

#[test]
fn abbreviates_a_path_under_the_home_directory() {
    let home = Some(OsString::from("/home/woba"));

    assert_eq!(
        abbreviate_home(Path::new("/home/woba/workbays/fix-retry"), home.clone()),
        "~/workbays/fix-retry"
    );
    assert_eq!(abbreviate_home(Path::new("/home/woba"), home), "~");
}

#[test]
fn leaves_a_path_outside_the_home_directory_alone() {
    let home = Some(OsString::from("/home/woba"));

    for path in ["/mnt/workbays/fix-retry", "/home/woba2/workbays"] {
        assert_eq!(abbreviate_home(Path::new(path), home.clone()), path);
    }
}

#[test]
fn leaves_a_path_alone_without_a_usable_home() {
    for home in [None, Some(OsString::new()), Some(OsString::from("."))] {
        assert_eq!(
            abbreviate_home(Path::new("/home/woba/workbays"), home),
            "/home/woba/workbays"
        );
    }
}
