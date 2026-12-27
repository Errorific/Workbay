use super::*;

/// The directory names of the bays in a listing, in the order it reports
/// them.
fn names(listing: &Listing) -> Vec<String> {
    listing
        .bays
        .iter()
        .map(|bay| bay_name(&bay.path).to_string_lossy().into_owned())
        .collect()
}

#[test]
fn lists_live_bays_in_name_order() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_bay(&root.join("zebra"));
    write_bay(&root.join("alpha"));
    write_archived(&root, "20261117T221412Z-archived");
    fs::write(root.join("notes.md"), "notes\n").expect("writes a file");

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(names(&listing), ["alpha", "zebra"]);
    assert!(listing.warnings.is_empty());
}

#[test]
fn lists_archived_bays_in_name_order() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_archived(&root, "20261130T090500Z-later");
    write_archived(&root, "20261117T221412Z-earlier");
    write_bay(&root.join("live"));

    let listing = list(&root, Location::Archive, None).expect("lists");

    assert_eq!(
        names(&listing),
        ["20261117T221412Z-earlier", "20261130T090500Z-later"]
    );
    assert!(listing.warnings.is_empty());
}

#[test]
fn describes_a_live_listing_as_a_table() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_bay(&root.join("zebra"));
    write_bay(&root.join("alpha"));

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(
        listing.describe(None),
        format!(
            "  Name   Created     Summary\n  alpha  2026-11-16  -\n  zebra  2026-11-16  -\n\n2 bays in {}",
            root.display()
        )
    );
}

#[test]
fn describes_an_archived_listing_with_the_restore_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = write_archived(&root, "20261117T221412Z-fix-retry");

    let listing = list(&root, Location::Archive, None).expect("lists");

    assert_eq!(
        listing.describe(None),
        format!(
            "  Name                        Archived    Summary\n  20261117T221412Z-fix-retry  2026-11-20  -\n\n1 archived bay in {}",
            root.join(ARCHIVE_DIRECTORY).display()
        )
    );
    assert_eq!(listing.bays[0].path, archived);
}

#[test]
fn describes_an_empty_listing() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    assert_eq!(
        list(&root, Location::Root, None)
            .expect("lists")
            .describe(None),
        format!("No bays in {}", root.display())
    );
    assert_eq!(
        list(&root, Location::Archive, None)
            .expect("lists")
            .describe(None),
        format!(
            "No archived bays in {}",
            root.join(ARCHIVE_DIRECTORY).display()
        )
    );
}

#[test]
fn a_missing_root_is_an_empty_listing_that_creates_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let listing = list(&root, Location::Root, None).expect("lists");

    assert!(listing.bays.is_empty());
    assert!(listing.warnings.is_empty());
    assert!(!root.exists(), "listing created the root");
}

#[test]
fn a_missing_archive_is_an_empty_listing_that_creates_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates the root");

    let listing = list(&root, Location::Archive, None).expect("lists");

    assert!(listing.bays.is_empty());
    assert!(listing.warnings.is_empty());
    assert!(!root.join(ARCHIVE_DIRECTORY).exists());
}

#[test]
fn a_root_that_is_not_a_directory_is_an_error() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::write(&root, "not a directory").expect("writes a file");

    let error = list(&root, Location::Root, None).expect_err("fails");

    assert!(matches!(error, Error::ReadBay { path, .. } if path == root));
}

#[test]
fn lists_a_live_bay_with_a_dot_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_bay(&root.join(".hidden"));

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(names(&listing), [".hidden"]);
    assert!(listing.warnings.is_empty());
}

#[test]
fn an_archive_that_is_not_a_directory_is_an_error() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates the root");
    let archive = root.join(ARCHIVE_DIRECTORY);
    fs::write(&archive, "not a directory").expect("writes a file");

    let error = list(&root, Location::Archive, None).expect_err("fails");

    assert!(matches!(error, Error::ReadBay { path, .. } if path == archive));
}

#[test]
fn warns_about_a_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let stray = root.join("stray");
    fs::create_dir_all(&stray).expect("creates the directory");
    write_bay(&root.join("fix-retry"));

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(names(&listing), ["fix-retry"]);
    assert_eq!(listing.warnings.len(), 1);
    assert!(
        listing.warnings[0].contains("the directory has no workbay.json manifest"),
        "{}",
        listing.warnings[0]
    );
}

#[test]
fn warns_about_a_dot_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(root.join(".git")).expect("creates the directory");
    write_bay(&root.join("fix-retry"));

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(names(&listing), ["fix-retry"]);
    assert_eq!(listing.warnings.len(), 1);
    assert!(
        listing.warnings[0].contains(".git")
            && listing.warnings[0].contains("the directory has no workbay.json manifest"),
        "{}",
        listing.warnings[0]
    );
}

#[cfg(unix)]
#[test]
fn warns_about_a_symbolic_link_in_the_root() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let real = root.join("fix-retry");
    write_bay(&real);
    symlink(&real, root.join("linked")).expect("links the bay");

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(names(&listing), ["fix-retry"]);
    assert_eq!(listing.warnings.len(), 1);
    assert!(
        listing.warnings[0].contains("symbolic link"),
        "{}",
        listing.warnings[0]
    );
}

#[test]
fn warns_about_a_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let broken = root.join("broken");
    write_bay(&broken);
    fs::write(broken.join(manifest::FILE_NAME), "not json").expect("writes the manifest");

    let listing = list(&root, Location::Root, None).expect("lists");

    assert!(listing.bays.is_empty());
    assert_eq!(listing.warnings.len(), 1);
    assert!(
        listing.warnings[0].contains("parsing manifest"),
        "{}",
        listing.warnings[0]
    );
}

#[test]
fn warns_about_a_live_bay_that_records_an_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let stale = root.join("fix-retry");
    fs::create_dir_all(&stale).expect("creates the bay");
    manifest::write(&stale, &archived_manifest()).expect("writes the manifest");

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(names(&listing), ["fix-retry"]);
    assert_eq!(listing.warnings.len(), 1);
    assert!(
        listing.warnings[0].contains("close it again to repair it"),
        "{}",
        listing.warnings[0]
    );
}

#[test]
fn warns_about_an_archived_bay_that_records_no_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261117T221412Z-fix-retry");
    fs::create_dir_all(&archived).expect("creates the archive entry");
    manifest::write(&archived, &manifest()).expect("writes the manifest");

    let listing = list(&root, Location::Archive, None).expect("lists");

    assert_eq!(names(&listing), ["20261117T221412Z-fix-retry"]);
    assert_eq!(listing.warnings.len(), 1);
    assert!(
        listing.warnings[0].contains("records no archive date"),
        "{}",
        listing.warnings[0]
    );
    assert!(
        listing
            .describe(None)
            .contains("20261117T221412Z-fix-retry  -           -\n"),
        "{}",
        listing.describe(None)
    );
}

#[test]
fn marks_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let project = bay.join("project-x").join("src");
    fs::create_dir_all(&project).expect("creates the nested directory");

    let listing = list(&root, Location::Root, Some(&project)).expect("lists");

    assert!(listing.describe(None).contains("@ fix-retry"));
}

#[test]
fn does_not_mark_a_bay_that_does_not_hold_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let sibling = root.join("other-bay");
    write_bay(&sibling);

    let listing = list(&root, Location::Root, Some(&sibling)).expect("lists");

    assert!(!listing.describe(None).contains("@ fix-retry"));
}

#[test]
fn marks_the_archived_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = write_archived(&root, "20261117T221412Z-fix-retry");

    let listing = list(&root, Location::Archive, Some(&archived)).expect("lists");

    assert!(
        listing
            .describe(None)
            .contains("@ 20261117T221412Z-fix-retry")
    );
}

#[test]
fn sorts_the_warnings_it_reports() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(root.join("zebra")).expect("creates the directory");
    fs::create_dir_all(root.join("alpha")).expect("creates the directory");

    let listing = list(&root, Location::Root, None).expect("lists");

    assert_eq!(listing.warnings.len(), 2);
    assert!(
        listing.warnings[0].contains("alpha"),
        "{}",
        listing.warnings[0]
    );
    assert!(
        listing.warnings[1].contains("zebra"),
        "{}",
        listing.warnings[1]
    );
}

#[test]
fn json_lists_the_bays_as_an_array() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_bay(&root.join("fix-retry"));

    let value: serde_json::Value = serde_json::from_str(
        &list(&root, Location::Root, None)
            .expect("lists")
            .to_json()
            .expect("renders"),
    )
    .expect("parses");

    assert_eq!(
        value,
        serde_json::json!({
            "bays": [{
                "path": root.join("fix-retry"),
                "version": manifest::VERSION,
                "slug": "fix-retry",
                "created_at": "2026-11-16T05:12:34Z",
            }],
        })
    );
}

#[test]
fn json_names_an_archived_bay_without_its_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = write_archived(&root, "20261117T221412Z-fix-retry");

    let value: serde_json::Value = serde_json::from_str(
        &list(&root, Location::Archive, None)
            .expect("lists")
            .to_json()
            .expect("renders"),
    )
    .expect("parses");

    assert_eq!(
        value,
        serde_json::json!({
            "bays": [{
                "path": archived,
                "version": manifest::VERSION,
                "slug": "fix-retry",
                "created_at": "2026-11-16T05:12:34Z",
                "archived_at": "2026-11-20T01:02:03Z",
            }],
        })
    );
}

#[test]
fn json_uses_an_archive_name_without_a_stamp_whole() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    write_archived(&root, "manual-entry");

    let value: serde_json::Value = serde_json::from_str(
        &list(&root, Location::Archive, None)
            .expect("lists")
            .to_json()
            .expect("renders"),
    )
    .expect("parses");

    assert_eq!(value["bays"][0]["slug"], serde_json::json!("manual-entry"));
}

#[test]
fn json_lists_no_bays_as_an_empty_array() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let value: serde_json::Value = serde_json::from_str(
        &list(&root, Location::Root, None)
            .expect("lists")
            .to_json()
            .expect("renders"),
    )
    .expect("parses");

    assert_eq!(value, serde_json::json!({"bays": []}));
}
