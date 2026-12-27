use std::fs;

use tempfile::TempDir;
use workbay::agent;

use crate::support::*;

#[test]
fn skills_remove_deletes_the_stub_and_its_empty_directory() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, workbay().stub());

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stdout,
        remove_output("~/store", Some(("workbay", Some(workbay().revision()))))
    );
    assert!(!path.exists());
    assert!(!store.join("skills").join(workbay().name).exists());
    assert!(
        store.join("skills").is_dir(),
        "the skills directory was removed"
    );
}

#[test]
fn skills_remove_reports_a_missing_skill() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", None));
    assert!(!store.exists(), "a missing store was created");
}

#[test]
fn skills_remove_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to remove the workbay skill at {}: revision 9 is newer than the bundled revision {}; run bay skills remove --dir {} --force to remove it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
    assert!(path.is_file());
}

#[test]
fn skills_remove_deletes_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", Some(("workbay", Some(9)))));
    assert!(!path.exists());
}

#[test]
fn skills_remove_refuses_an_unrecognised_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: {}: the file has no readable frontmatter; run bay skills remove --dir {} --force to remove it\n",
            path.display(),
            store.display()
        )
    );
    assert!(path.is_file());
}

#[test]
fn skills_remove_deletes_an_empty_directory_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", Some(("workbay", None))));
    assert!(!path.exists());
    assert!(!store.join("skills").join(workbay().name).exists());
    assert!(store.join("skills").is_dir());
}

#[test]
fn skills_remove_refuses_a_directory_that_holds_another_file() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");
    fs::write(path.join("notes.md"), "notes").expect("writes a file beside the path");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert!(
        stderr.starts_with(&format!("bay: removing skill {}: ", path.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(stderr.contains("Directory not empty"), "{stderr}");
    assert!(path.join("notes.md").is_file());
}

#[cfg(unix)]
#[test]
fn skills_remove_reports_the_linked_directory_it_removed() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let dotfiles = directory.path().join("dotfiles").join(workbay().name);
    fs::create_dir_all(&dotfiles).expect("creates the target directory");
    fs::write(dotfiles.join("SKILL.md"), workbay().stub()).expect("writes the target");

    let skill_directory = store.join("skills").join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(&dotfiles, &skill_directory).expect("creates the directory link");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "remove", "--dir", store_arg],
    ));

    let other = agent::Skill::find("working-in-a-bay").expect("the conduct skill is bundled");
    assert_eq!(
        stdout,
        format!(
            "✓ Removed {} skill {} at ~/store/skills/{}\n{} skill is not installed under ~/store\n",
            workbay().name,
            workbay().revision(),
            workbay().name,
            other.name
        )
    );
    assert_eq!(
        fs::read_to_string(dotfiles.join("SKILL.md")).expect("reads the target"),
        workbay().stub()
    );

    symlink(&dotfiles, &skill_directory).expect("creates the directory link again");
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "remove", "--dir", store_arg, "--json"],
    ));
    let removed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        removed[0]["path"],
        serde_json::json!(skill_directory.to_string_lossy())
    );
    assert_eq!(removed[0]["removed"], serde_json::json!(true));
}

#[test]
fn skills_remove_deletes_an_unrecognised_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", Some(("workbay", None))));
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn skills_remove_unlinks_a_symlinked_stub() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let target = directory.path().join("dotfiles").join("SKILL.md");
    fs::create_dir_all(target.parent().expect("has a parent")).expect("creates the target");
    fs::write(&target, workbay().stub()).expect("writes the target");

    let path = store.join("skills").join(workbay().name).join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stdout,
        remove_output("~/store", Some(("workbay", Some(workbay().revision()))))
    );
    assert!(
        fs::symlink_metadata(&path).is_err(),
        "the installed link is still there"
    );
    assert_eq!(
        fs::read_to_string(&target).expect("reads the target"),
        workbay().stub()
    );
}

#[test]
fn skills_remove_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    write_stub_at(&store, workbay().stub());

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "remove", "--dir", store_arg, "--json"],
    ));
    let removed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(removed[0]["name"], serde_json::json!("workbay"));
    assert_eq!(
        removed[0]["revision"],
        serde_json::json!(workbay().revision())
    );
    assert_eq!(
        removed[0]["path"],
        serde_json::json!(skill_path(store_arg, workbay()))
    );
    assert_eq!(removed[0]["removed"], serde_json::json!(true));
    assert!(removed[0].get("changed").is_none(), "{removed}");
    assert_eq!(removed[1]["removed"], serde_json::json!(false));
    assert!(removed[1]["revision"].is_null(), "{removed}");
}
