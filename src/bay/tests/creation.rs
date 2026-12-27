use super::*;

#[test]
fn accepts_lowercase_names() {
    for value in ["a", "fix-retry", "task-42", "9-lives"] {
        assert_eq!(Slug::parse(value).expect("valid").as_str(), value);
    }
}

#[test]
fn accepts_a_name_at_the_length_limit() {
    let value = "a".repeat(MAX_SLUG_LENGTH);

    assert_eq!(Slug::parse(&value).expect("valid").as_str(), value.as_str());
}

#[test]
fn rejects_names_that_are_not_safe_directory_names() {
    let too_long = "a".repeat(MAX_SLUG_LENGTH + 1);
    for value in [
        "",
        "Fix-Retry",
        "fix_retry",
        "-fix",
        "fix-",
        "fix--retry-",
        "fix retry",
        "../escape",
        "/absolute",
        ".hidden",
        "café",
        "fix.retry",
    ] {
        assert!(
            matches!(Slug::parse(value), Err(Error::InvalidSlug { slug }) if slug == value),
            "accepted {value:?}"
        );
    }
    assert!(Slug::parse(&too_long).is_err(), "accepted the length limit");
}

#[test]
fn creates_the_root_the_bay_and_its_manifest() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let created = create(&root, &slug("fix-retry"), None, None).expect("creates");

    assert_eq!(created.path, root.join("fix-retry"));
    assert!(created.path.is_dir());
    let text = fs::read_to_string(created.path.join(manifest::FILE_NAME)).expect("reads");
    let read: Manifest = serde_json::from_str(&text).expect("parses");
    assert_eq!(read.version, manifest::VERSION);
    assert_eq!(created.name, OsString::from("fix-retry"));
    assert!(read.archived_at.is_none());
    assert_eq!(
        fs::read_to_string(created.path.join(agent::INSTRUCTIONS_FILE_NAME))
            .expect("reads the instructions"),
        agent::instructions()
    );
}

#[test]
fn refuses_an_existing_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let existing = root.join("fix-retry");
    fs::create_dir_all(&existing).expect("creates directory");
    fs::write(existing.join("notes.md"), "work in progress").expect("writes file");

    let error = create(&root, &slug("fix-retry"), None, None).expect_err("refuses");

    assert!(matches!(error, Error::BayExists { path } if path == existing));
    assert_eq!(
        fs::read_to_string(existing.join("notes.md")).expect("reads"),
        "work in progress"
    );
    assert!(!existing.join(manifest::FILE_NAME).exists());
}

#[test]
fn refuses_an_existing_file_at_the_bay_path() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates root");
    fs::write(root.join("fix-retry"), "not a bay").expect("writes file");

    let error = create(&root, &slug("fix-retry"), None, None).expect_err("refuses");

    assert!(matches!(error, Error::BayExists { .. }));
}

#[test]
fn creates_a_bay_with_a_generated_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let created = create_generated(&root, None, None).expect("creates");

    let name = created.name.to_str().expect("the name is UTF-8");
    assert!(Slug::parse(name).is_ok());
    assert_eq!(created.path, root.join(name));
    assert!(created.path.join(manifest::FILE_NAME).is_file());
    assert_eq!(
        fs::read_to_string(created.path.join(agent::INSTRUCTIONS_FILE_NAME))
            .expect("reads the instructions"),
        agent::instructions()
    );
}

#[test]
fn refuses_a_generated_name_that_does_not_have_the_expected_shape() {
    assert_eq!(
        generated_slug("oddly-calm-dog").expect("accepts").as_str(),
        "oddly-calm-dog"
    );

    for value in [
        "bad-name",
        "oddly-calm",
        "oddly-calm-dog-extra",
        "Oddly-calm-dog",
        "oddly-calm-42",
        "a-calm-dog",
        "oddly-calm-calm",
    ] {
        let error = generated_slug(value).expect_err("refuses");
        let matches_name = matches!(
            &error,
            Error::InvalidGeneratedSlug { name } if name.as_str() == value
        );
        assert!(matches_name, "unexpected error for {value:?}: {error}");
    }
}

#[test]
fn refuses_to_generate_when_a_word_list_has_no_usable_words() {
    for petnames in [
        Petnames::new("", "", ""),
        Petnames::new("oddly", "", "dog"),
        Petnames::new("oddly", "calm", ""),
    ] {
        let error = require_usable_generated_words(&petnames).expect_err("refuses");
        assert!(matches!(error, Error::GeneratedSlugUnavailable));
    }
}

#[test]
fn generated_word_lists_hold_short_distinct_words() {
    let petnames = generated_petnames().expect("generates");
    let mut words = Vec::new();

    for list in [&petnames.adverbs, &petnames.adjectives, &petnames.nouns] {
        assert!(!list.is_empty());
        for word in list.iter() {
            assert!(
                is_generated_word(word),
                "unexpected generated word {word:?}"
            );
            words.push(*word);
        }
    }

    let total = words.len();
    words.sort_unstable();
    words.dedup();
    assert_eq!(words.len(), total, "a word appears in more than one list");
}

#[test]
fn generated_names_are_three_distinct_short_words() {
    let petnames = generated_petnames().expect("generates");
    let mut rng = rand::rng();
    let longest = GENERATED_WORD_COUNT as usize * GENERATED_WORD_MAX_LENGTH
        + (GENERATED_WORD_COUNT as usize - 1);

    for name in petnames
        .namer(GENERATED_WORD_COUNT, "-")
        .iter(&mut rng)
        .take(200)
    {
        let slug = Slug::parse(&name).expect("generated name is a valid slug");
        let words: Vec<&str> = slug.as_str().split('-').collect();
        assert_eq!(words.len(), GENERATED_WORD_COUNT as usize);

        let mut distinct = words.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), words.len(), "repeated word in {name}");

        for word in words {
            assert!(is_generated_word(word), "unexpected word in {name}");
        }
        assert!(name.len() <= longest, "generated name is too long: {name}");
    }
}

#[test]
fn retries_a_generated_name_that_already_exists() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let existing = root.join("oddly-calm-dog");
    fs::create_dir_all(&existing).expect("creates directory");
    fs::write(existing.join("notes.md"), "work in progress").expect("writes file");
    let mut candidates = [slug("oddly-calm-dog"), slug("luckily-able-ant")].into_iter();

    let created = create_generated_with(&root, None, None, || {
        Ok(candidates.next().expect("a candidate"))
    })
    .expect("creates");

    assert_eq!(created.name, OsString::from("luckily-able-ant"));
    assert_eq!(
        fs::read_to_string(existing.join("notes.md")).expect("reads"),
        "work in progress"
    );
}

#[test]
fn retries_a_generated_name_that_is_an_existing_file() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let existing = root.join("oddly-calm-dog");
    fs::create_dir_all(&root).expect("creates root");
    fs::write(&existing, "not a bay").expect("writes file");
    let mut candidates = [slug("oddly-calm-dog"), slug("luckily-able-ant")].into_iter();

    let created = create_generated_with(&root, None, None, || {
        Ok(candidates.next().expect("a candidate"))
    })
    .expect("creates");

    assert_eq!(created.name, OsString::from("luckily-able-ant"));
    assert_eq!(fs::read_to_string(&existing).expect("reads"), "not a bay");
}

#[test]
fn reports_when_generated_names_are_all_taken() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let existing = root.join("fix-retry");
    fs::create_dir_all(&existing).expect("creates directory");
    fs::write(existing.join("notes.md"), "work in progress").expect("writes file");

    let error =
        create_generated_with(&root, None, None, || Ok(slug("fix-retry"))).expect_err("fails");

    assert!(matches!(
        error,
        Error::SlugGenerationExhausted { attempts } if attempts == MAX_GENERATED_ATTEMPTS
    ));
    assert_eq!(
        fs::read_to_string(existing.join("notes.md")).expect("reads"),
        "work in progress"
    );
    assert!(!existing.join(manifest::FILE_NAME).exists());
    let entries: Vec<_> = fs::read_dir(&root)
        .expect("reads root")
        .map(|entry| entry.expect("reads entry").file_name())
        .collect();
    assert_eq!(entries, vec![OsString::from("fix-retry")]);
}

#[test]
fn reports_a_root_that_cannot_be_created() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::write(&root, "not a directory").expect("writes file");

    let error = create(&root, &slug("fix-retry"), None, None).expect_err("fails");

    assert!(matches!(error, Error::CreateWorkbaysRoot { path, .. } if path == root));
}

#[test]
fn describes_the_created_bay_with_an_absolute_path() {
    let directory = TempDir::new().expect("temp dir");
    let created = create(directory.path(), &slug("fix-retry"), None, None).expect("creates");

    assert_eq!(
        created.describe(Some(OsString::from("/home/woba"))),
        format!("✓ Created bay fix-retry at {}", created.path.display())
    );
}

#[test]
fn describes_the_created_bay_with_an_abbreviated_path() {
    let created = Created {
        path: PathBuf::from("/home/woba/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: manifest(),
    };

    assert_eq!(
        created.describe(Some(OsString::from("/home/woba"))),
        "✓ Created bay fix-retry at ~/workbays/fix-retry"
    );
}

#[test]
fn removes_the_directory_when_the_manifest_cannot_be_written() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let error = create_with(&root, &slug("fix-retry"), None, None, |bay, _| {
        // Leave a manifest behind, as a failed directory sync after a
        // successful rename would.
        fs::write(bay.join(manifest::FILE_NAME), "{}").expect("writes a manifest");
        Err(Error::WriteManifest {
            path: bay.join(manifest::FILE_NAME),
            source: io::Error::other("disk full"),
        })
    })
    .expect_err("fails");

    assert!(matches!(error, Error::WriteManifest { .. }));
    assert!(
        !root.join("fix-retry").exists(),
        "a failed attempt left a bay behind"
    );
}

#[test]
fn removes_the_directory_when_the_instructions_cannot_be_written() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let error = create_with(&root, &slug("fix-retry"), None, None, |bay, _| {
        Err(Error::WriteAgentInstructions {
            path: bay.join(agent::INSTRUCTIONS_FILE_NAME),
            source: io::Error::other("disk full"),
        })
    })
    .expect_err("fails");

    assert!(matches!(error, Error::WriteAgentInstructions { .. }));
    assert!(
        !root.join("fix-retry").exists(),
        "a failed attempt left a bay behind"
    );
}

#[test]
fn json_names_the_bay_and_its_manifest_fields() {
    let directory = TempDir::new().expect("temp dir");
    let created = create(directory.path(), &slug("fix-retry"), None, None).expect("creates");

    let value: serde_json::Value =
        serde_json::from_str(&created.to_json().expect("renders")).expect("parses");

    assert_eq!(value["path"], serde_json::json!(created.path));
    assert_eq!(value["version"], serde_json::json!(manifest::VERSION));
    assert_eq!(value["slug"], serde_json::json!("fix-retry"));
    assert!(value["created_at"].is_string());
}

#[test]
fn finds_a_bay_by_slug() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    write_bay(&bay);

    assert_eq!(
        find_named(directory.path(), &slug("fix-retry")).expect("finds"),
        bay
    );
}

#[test]
fn find_named_reports_a_bay_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates the root");

    let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

    assert!(matches!(error, Error::BayNotFound { path } if path == root.join("fix-retry")));
}

#[test]
fn find_named_names_the_root_when_it_is_missing() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");

    let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

    assert!(
        matches!(error, Error::WorkbaysRootNotDirectory { path, root: reported }
            if path == root.join("fix-retry") && reported == root),
        "a missing root was reported as a missing bay"
    );
}

#[test]
fn find_named_reports_a_root_that_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::write(&root, "not a directory").expect("writes a file");

    let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

    assert!(
        matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
    );
}

#[cfg(unix)]
#[test]
fn find_named_reports_a_root_below_a_file() {
    let directory = TempDir::new().expect("temp dir");
    let blocker = directory.path().join("blocker");
    fs::write(&blocker, "not a directory").expect("writes a file");
    let root = blocker.join("workbays");

    let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

    assert!(
        matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
    );
}

#[test]
fn find_named_reports_a_directory_without_a_manifest() {
    let directory = TempDir::new().expect("temp dir");
    let unknown = directory.path().join("notes");
    fs::create_dir_all(&unknown).expect("creates the directory");

    let error = find_named(directory.path(), &slug("notes")).expect_err("fails");

    assert!(matches!(error, Error::NotABay { path } if path == unknown));
}

#[test]
fn require_bay_reports_a_manifest_that_is_not_a_file() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    fs::create_dir_all(bay.join(manifest::FILE_NAME)).expect("creates a directory as a manifest");

    let error = status(&bay).expect_err("fails");

    assert!(
        matches!(error, Error::ManifestNotAFile { path } if path == bay.join(manifest::FILE_NAME))
    );
}

#[cfg(unix)]
#[test]
fn status_reports_a_bay_it_cannot_inspect() {
    let directory = TempDir::new().expect("temp dir");
    let blocker = directory.path().join("blocker");
    fs::write(&blocker, "not a directory").expect("writes a file");
    let bay = blocker.join("fix-retry");

    let error = status(&bay).expect_err("fails");

    assert!(matches!(error, Error::ReadBay { path, .. } if path == bay));
}

#[cfg(unix)]
#[test]
fn require_bay_reports_a_symbolic_link_manifest() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    fs::create_dir_all(&bay).expect("creates the bay directory");
    let elsewhere = directory.path().join("manifest.json");
    fs::write(&elsewhere, "{}").expect("writes a file");
    symlink(&elsewhere, bay.join(manifest::FILE_NAME)).expect("links the manifest");

    let error = status(&bay).expect_err("fails");

    assert!(
        matches!(error, Error::ManifestIsSymbolicLink { path } if path == bay.join(manifest::FILE_NAME))
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_in_the_root_is_not_a_bay() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let real = directory.path().join("real").join("fix-retry");
    write_bay(&real);
    fs::create_dir_all(&root).expect("creates the root");
    let link = root.join("fix-retry");
    symlink(&real, &link).expect("links the bay");

    let named = find_named(&root, &slug("fix-retry")).expect_err("fails");
    let containing = find_containing(&root, &real).expect_err("fails");

    assert!(matches!(named, Error::BayIsSymbolicLink { path } if path == link));
    assert!(
        matches!(containing, Error::NotInsideBay { .. }),
        "the bay's real directory is outside the root"
    );
}

#[test]
fn finds_the_bay_when_the_working_directory_is_the_bay_itself() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    write_bay(&bay);

    assert_eq!(find_containing(directory.path(), &bay).expect("finds"), bay);
}

#[test]
fn finds_the_bay_that_contains_a_directory_in_one_of_its_projects() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    write_bay(&bay);
    let nested = bay.join("project-x").join("src");
    fs::create_dir_all(&nested).expect("creates the nested directory");

    assert_eq!(
        find_containing(directory.path(), &nested).expect("finds"),
        bay
    );
}

#[test]
fn find_containing_reports_the_root_as_holding_no_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates the root");

    let error = find_containing(&root, &root).expect_err("fails");

    assert!(matches!(error, Error::NotInsideBay { root: reported, .. } if reported == root));
}

#[test]
fn find_containing_reports_a_directory_outside_the_root() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates the root");

    let error = find_containing(&root, directory.path()).expect_err("fails");

    assert!(matches!(error, Error::NotInsideBay { .. }));
}

#[test]
fn find_containing_does_not_treat_a_sibling_of_the_root_as_below_it() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    fs::create_dir_all(&root).expect("creates the root");
    let sibling = directory.path().join("workbays-old").join("fix-retry");
    write_bay(&sibling);

    let error = find_containing(&root, &sibling).expect_err("fails");

    assert!(matches!(error, Error::NotInsideBay { .. }));
}

#[test]
fn find_containing_reports_the_archive_as_holding_no_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let archived = root
        .join(ARCHIVE_DIRECTORY)
        .join("20261120T010203Z-fix-retry");
    write_bay(&archived);

    let error = find_containing(&root, &archived).expect_err("fails");

    assert!(
        matches!(error, Error::ArchiveIsNotABay { path } if path == root.join(ARCHIVE_DIRECTORY))
    );
}

#[test]
fn find_containing_reports_a_top_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let unknown = directory.path().join("notes");
    let nested = unknown.join("scratch");
    fs::create_dir_all(&nested).expect("creates the directories");

    let error = find_containing(directory.path(), &nested).expect_err("fails");

    assert!(matches!(error, Error::NotABay { path } if path == unknown));
}

#[cfg(unix)]
#[test]
fn find_containing_reports_a_bay_below_a_root_reached_through_a_symbolic_link() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let real = directory.path().join("real");
    let bay = real.join("fix-retry");
    write_bay(&bay);
    let nested = bay.join("notes");
    fs::create_dir_all(&nested).expect("creates the nested directory");
    let link = directory.path().join("workbays");
    symlink(&real, &link).expect("links the root");

    assert_eq!(
        find_containing(&link, &nested).expect("finds"),
        link.join("fix-retry")
    );
}

#[cfg(unix)]
#[test]
fn find_named_finds_a_bay_below_a_root_reached_through_a_symbolic_link() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let real = directory.path().join("real");
    let bay = real.join("fix-retry");
    write_bay(&bay);
    let link = directory.path().join("workbays");
    symlink(&real, &link).expect("links the root");

    assert_eq!(
        find_named(&link, &slug("fix-retry")).expect("finds"),
        link.join("fix-retry")
    );
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_root_names_the_bay_it_points_at() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("real-bay");
    write_bay(&bay);
    let alias = root.join("alias");
    symlink(&bay, &alias).expect("links the bay");

    assert_eq!(find_containing(&root, &alias).expect("finds"), bay);
}

#[cfg(unix)]
#[test]
fn a_working_directory_reached_through_a_symbolic_link_is_outside_the_bay() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("workbays");
    let bay = root.join("fix-retry");
    write_bay(&bay);
    let elsewhere = directory.path().join("elsewhere").join("project-x");
    fs::create_dir_all(&elsewhere).expect("creates the directory");
    symlink(&elsewhere, bay.join("project-x")).expect("links the project");

    // The operating system reports the resolved working directory, so the
    // bay cannot be recovered from a project that links out of it.
    let from = elsewhere.canonicalize().expect("resolves");
    let error = find_containing(&root, &from).expect_err("fails");

    assert!(matches!(error, Error::NotInsideBay { .. }));
}

#[test]
fn status_reports_the_manifest_of_the_bay() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    write_bay(&bay);

    let status = status(&bay).expect("reports");

    assert_eq!(status.path, bay);
    assert_eq!(status.name, OsString::from("fix-retry"));
    assert_eq!(status.manifest.version, manifest::VERSION);
    assert_eq!(
        status.manifest.created_at.to_string(),
        "2026-11-16T05:12:34Z"
    );
    assert!(status.manifest.archived_at.is_none());
}

#[test]
fn status_reports_a_missing_bay_before_reading_a_manifest() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");

    let error = status(&bay).expect_err("fails");

    assert!(matches!(error, Error::BayNotFound { path } if path == bay));
}

#[test]
fn status_names_the_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    fs::create_dir_all(&bay).expect("creates the bay directory");
    fs::write(bay.join(manifest::FILE_NAME), "not json").expect("writes the manifest");

    let error = status(&bay).expect_err("fails");

    assert!(
        matches!(error, Error::ParseManifest { path, .. } if path == bay.join(manifest::FILE_NAME))
    );
}

#[test]
fn describes_the_bay_with_an_abbreviated_path() {
    let status = Status {
        path: PathBuf::from("/home/woba/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: manifest(),
        projects: Vec::new(),
    };

    assert_eq!(
        status.describe(Some(OsString::from("/home/woba"))),
        "✓ Bay fix-retry at ~/workbays/fix-retry, created 2026-11-16T05:12:34Z"
    );
}

#[test]
fn describes_an_archived_bay_with_its_archive_date() {
    let mut manifest = manifest();
    manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
    let status = Status {
        path: PathBuf::from("/mnt/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest,
        projects: Vec::new(),
    };

    assert_eq!(
        status.describe(None),
        "✓ Bay fix-retry at /mnt/workbays/fix-retry, created 2026-11-16T05:12:34Z, archived 2026-11-20T01:02:03Z"
    );
}

#[test]
fn json_names_the_bay_and_the_manifest_it_was_read_from() {
    let status = Status {
        path: PathBuf::from("/home/woba/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest: manifest(),
        projects: Vec::new(),
    };

    let value: serde_json::Value =
        serde_json::from_str(&status.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value,
        serde_json::json!({
            "path": "/home/woba/workbays/fix-retry",
            "version": manifest::VERSION,
            "slug": "fix-retry",
            "created_at": "2026-11-16T05:12:34Z",
            "status": "clean",
            "projects": [],
        })
    );
}

#[test]
fn json_records_the_archive_date_of_an_archived_bay() {
    let mut manifest = manifest();
    manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
    let status = Status {
        path: PathBuf::from("/mnt/workbays/fix-retry"),
        name: OsString::from("fix-retry"),
        manifest,
        projects: Vec::new(),
    };

    let value: serde_json::Value =
        serde_json::from_str(&status.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value["archived_at"],
        serde_json::json!("2026-11-20T01:02:03Z")
    );
    assert_eq!(value.as_object().expect("an object").len(), 7);
}

#[test]
fn a_bay_with_no_projects_is_safe_to_close() {
    let directory = TempDir::new().expect("temp dir");
    let bay = directory.path().join("fix-retry");
    write_bay(&bay);
    fs::write(bay.join("notes.md"), "scratch").expect("writes a file");

    assert!(status(&bay).expect("reports").is_safe_to_close());
}
