use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn projects_lists_a_checkout_once_when_its_library_is_configured_twice() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    write_library_config(directory.path(), &[&library, &library]);

    let stdout = success(&run_in(directory.path(), &["projects"]));
    assert_eq!(stdout, "  Name   Path\n  alpha  ~/src/alpha\n\n1 project\n");

    let stdout = success(&run_in(directory.path(), &["projects", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [{
                "name": "alpha",
                "path": library.join("alpha"),
            }],
        })
    );
}

#[test]
fn projects_marks_a_shadowed_checkout_and_keeps_it_in_the_listing() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo(&first.join("alpha"));
    create_repo(&second.join("alpha"));
    write_library_config(directory.path(), &[&first, &second]);

    let stdout = success(&run_in(directory.path(), &["projects"]));
    assert_eq!(
        stdout,
        "  Name   Path\n  alpha  ~/first/alpha\n  alpha  ~/second/alpha (shadowed by ~/first/alpha)\n\n2 projects\n"
    );

    let stdout = success(&run_in(directory.path(), &["projects", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [
                {
                    "name": "alpha",
                    "path": first.join("alpha"),
                },
                {
                    "name": "alpha",
                    "path": second.join("alpha"),
                    "shadowed_by": first.join("alpha"),
                },
            ],
        })
    );
}

#[test]
fn projects_skips_entries_that_are_not_checkouts() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    fs::create_dir_all(library.join("plain")).expect("creates a plain directory");
    fs::write(library.join("notes.txt"), "notes\n").expect("writes a file");
    create_repo(&library.join("group").join("nested"));
    create_repo(&library.join(".hidden"));
    std::os::unix::fs::symlink(library.join("alpha"), library.join("linked"))
        .expect("creates a symlink");
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["projects"]));

    assert_eq!(stdout, "  Name   Path\n  alpha  ~/src/alpha\n\n1 project\n");
}

#[test]
fn projects_skips_a_missing_library_and_lists_the_ones_that_exist() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("missing");
    let present = directory.path().join("present");
    create_repo(&present.join("alpha"));
    write_library_config(directory.path(), &[&missing, &present]);

    let stdout = success(&run_in(directory.path(), &["projects"]));

    assert_eq!(
        stdout,
        "  Name   Path\n  alpha  ~/present/alpha\n\n1 project\n"
    );
}

#[test]
fn projects_reports_no_projects_when_none_are_configured() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["projects"]));
    assert_eq!(stdout, "No projects in the configured project libraries\n");

    let stdout = success(&run_in(directory.path(), &["projects", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value, serde_json::json!({"projects": []}));
}

#[test]
fn projects_fails_when_a_library_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let file = directory.path().join("not-a-directory");
    fs::write(&file, "not a library\n").expect("writes the file");
    write_library_config(directory.path(), &[&file]);

    let stderr = failure(&run_in(directory.path(), &["projects"]));

    assert!(
        stderr.starts_with(&format!("bay: reading project library {}:", file.display())),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn projects_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    write_library_config(directory.path(), &[&library]);
    let before = snapshot(directory.path());

    success(&run_in(directory.path(), &["projects"]));
    success(&run_in(directory.path(), &["projects", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay projects changed the working tree"
    );
}

#[test]
fn libraries_update_fast_forwards_clean_checkouts_and_reports() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let alpha = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    add_project_to_library(directory.path(), &library, "beta", "beta");
    advance_remote(
        directory.path(),
        &alpha,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_update_report(
        &stdout,
        &["✓ alpha updated (main)", "✓ beta already up to date (main)"],
        "2 projects: 1 updated, 1 up to date",
    );
    let remote_tip = git_stdout(&alpha, &["rev-parse", "refs/heads/main"]);
    assert_eq!(
        git_stdout(&library.join("alpha"), &["rev-parse", "main"]),
        remote_tip
    );
    assert_eq!(
        fs::read_to_string(library.join("alpha").join("remote.txt")).expect("reads the file"),
        "updated\n"
    );
}
