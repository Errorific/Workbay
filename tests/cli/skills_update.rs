use std::fs;

use tempfile::TempDir;
use workbay::agent;

use crate::support::*;

#[test]
fn skills_update_refreshes_an_older_stub() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = write_stub_at(&store, &stub_with_revision("0"));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg],
    ));
    assert_eq!(stdout, update_output("~/store", Some(("workbay", true))));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg],
    ));
    assert_eq!(stdout, update_output("~/store", Some(("workbay", false))));
}

#[test]
fn skills_update_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "update",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to downgrade the workbay skill at {} from revision 9 to revision {}: it was installed by a newer version of bay; run bay skills update --dir {} --force to downgrade it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        stub_with_revision("9")
    );
}

#[test]
fn skills_update_replaces_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--force"],
    ));

    assert_eq!(stdout, update_output("~/store", Some(("workbay", true))));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn skills_update_refuses_an_unrecognised_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "update",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: {}: the file has no readable frontmatter; run bay skills install --dir {} --force to replace it\n",
            path.display(),
            store.display()
        )
    );
}

#[test]
fn skills_update_replaces_an_unrecognised_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = write_stub_at(&store, "different");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--force"],
    ));

    assert_eq!(stdout, update_output("~/store", Some(("workbay", true))));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn skills_update_reports_a_missing_skill() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "update",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(stdout, update_output("~/store", None));
}

#[test]
fn skills_update_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    write_stub_at(&store, &stub_with_revision("0"));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--json"],
    ));
    let updated: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    for (entry, skill) in updated
        .as_array()
        .expect("an array")
        .iter()
        .zip(agent::Skill::stubbed())
    {
        assert_eq!(entry["name"], serde_json::json!(skill.name));
        assert_eq!(entry["revision"], serde_json::json!(skill.revision()));
        assert!(entry.get("version").is_none(), "{entry}");
    }
    assert_eq!(
        updated[0]["installed"],
        serde_json::json!(true),
        "{updated}"
    );
    assert_eq!(updated[0]["changed"], serde_json::json!(true));
    assert_eq!(updated[1]["installed"], serde_json::json!(false));
    assert_eq!(updated[1]["changed"], serde_json::json!(false));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--json"],
    ));
    let updated: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(updated[0]["changed"], serde_json::json!(false));

    let empty = TempDir::new().expect("temp dir");
    let empty_store = empty.path().join("store");
    let stdout = success(&run_in(
        empty.path(),
        &[
            "skills",
            "update",
            "--dir",
            empty_store.to_str().expect("a UTF-8 path"),
            "--json",
        ],
    ));
    let updated: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    for entry in updated.as_array().expect("an array") {
        assert_eq!(entry["installed"], serde_json::json!(false));
        assert_eq!(entry["changed"], serde_json::json!(false));
    }
}
