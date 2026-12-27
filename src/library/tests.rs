use super::update::fast_forward_refusal;
use super::*;
use tempfile::TempDir;

fn name(value: &str) -> Name {
    Name::parse(value).expect("a valid project name")
}

fn write_config(directory: &Path) -> PathBuf {
    directory.join("config.toml")
}

#[test]
fn accepts_names_that_are_a_single_directory() {
    for value in ["repo", "daily-note-calendar", "my.repo", "a_b"] {
        assert_eq!(name(value).as_str(), value);
    }
}

#[test]
fn rejects_names_that_are_paths_or_hidden() {
    for value in ["", ".", "..", ".git", "owner/repo", "../repo", "a\\b"] {
        assert!(
            matches!(Name::parse(value), Err(Error::InvalidProjectName { name }) if name == value),
            "accepted {value:?}"
        );
    }
}

#[test]
fn an_empty_library_is_reported_as_such() {
    let directory = TempDir::new().expect("temp dir");
    let config_path = write_config(directory.path());

    let error = find(&[], &name("repo"), &config_path).expect_err("fails");

    assert!(matches!(
        error,
        Error::ProjectLibraryEmpty { name, path }
            if name == "repo" && path == config_path
    ));
}

#[test]
fn a_missing_project_names_the_libraries_searched() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    fs::create_dir_all(&first).expect("creates the library");
    fs::create_dir_all(&second).expect("creates the library");

    let error = find(
        &[first.clone(), second.clone()],
        &name("repo"),
        &write_config(directory.path()),
    )
    .expect_err("fails");

    assert!(matches!(
        error,
        Error::ProjectNotFound { name, searched }
            if name == "repo"
                && searched == format!("{}, {}", first.display(), second.display())
    ));
}

#[test]
fn a_plain_directory_is_not_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    fs::create_dir_all(library.join("repo")).expect("creates the directory");

    let error =
        find(&[library], &name("repo"), &write_config(directory.path())).expect_err("fails");

    assert!(matches!(error, Error::ProjectNotFound { .. }));
}

#[test]
fn an_empty_listing_says_there_are_no_projects() {
    let listing = Listing {
        projects: Vec::new(),
    };

    assert_eq!(
        listing.describe(None),
        "No projects in the configured project libraries"
    );
    assert_eq!(
        listing.to_json().expect("renders"),
        "{\n  \"projects\": []\n}"
    );
}

#[test]
fn a_listing_marks_only_the_shadowed_project_and_abbreviates_paths() {
    let home = Some(OsString::from("/home/woba"));
    let listing = Listing {
        projects: vec![
            Listed {
                name: "alpha".to_owned(),
                path: PathBuf::from("/home/woba/first/alpha"),
                shadowed_by: None,
            },
            Listed {
                name: "alpha".to_owned(),
                path: PathBuf::from("/home/woba/second/alpha"),
                shadowed_by: Some(PathBuf::from("/home/woba/first/alpha")),
            },
        ],
    };

    assert_eq!(
        listing.describe(home),
        "  Name   Path\n  alpha  ~/first/alpha\n  alpha  ~/second/alpha (shadowed by ~/first/alpha)\n\n2 projects"
    );

    let value: serde_json::Value =
        serde_json::from_str(&listing.to_json().expect("renders")).expect("parses");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [
                {
                    "name": "alpha",
                    "path": "/home/woba/first/alpha",
                },
                {
                    "name": "alpha",
                    "path": "/home/woba/second/alpha",
                    "shadowed_by": "/home/woba/first/alpha",
                },
            ],
        })
    );
}

#[test]
fn fast_forward_refusals_are_recognised_by_header_and_keep_path_spacing() {
    assert_eq!(
        fast_forward_refusal(
            "error: The following untracked working tree files would be overwritten by merge:\n\t  spaced name  \nPlease move or remove them before you merge.\nAborting\n"
        ),
        Some((true, Some("  spaced name  ")))
    );
    assert_eq!(
        fast_forward_refusal(
            "error: Updating the following directories would lose untracked files in them:\n\tbuild\n\nAborting\n"
        ),
        Some((true, Some("build")))
    );
    assert_eq!(
        fast_forward_refusal(
            "error: Your local changes to the following files would be overwritten by merge:\n\tfile.txt\nPlease commit your changes or stash them before you merge.\nAborting\n"
        ),
        Some((false, Some("file.txt")))
    );
    assert_eq!(
        fast_forward_refusal("fatal: something mentioning untracked working tree files\n\tfile\n"),
        None
    );
}

#[test]
fn listing_ignores_missing_libraries_and_reports_unreadable_ones() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("missing");

    let listing = list(&[missing]).expect("missing libraries are skipped");
    assert!(listing.projects.is_empty());

    let file = directory.path().join("not-a-directory");
    fs::write(&file, "not a library\n").expect("writes the file");
    let error = list(std::slice::from_ref(&file)).expect_err("a file cannot be a library");
    assert!(matches!(
        error,
        Error::ReadProjectLibrary { path, .. } if path == file
    ));
}
