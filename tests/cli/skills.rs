use std::fs;

use tempfile::TempDir;
use workbay::agent;

use crate::support::*;

#[test]
fn skills_status_reports_the_store_while_the_create_check_is_off() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = false\n");
    let store = directory.path().join("store");
    write_stub_at(&store, &stub_with_revision("0"));

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &[
            "skills",
            "status",
            "--dir",
            store.to_str().expect("a text path"),
        ],
    ));

    assert_eq!(stderr, "");
    assert!(stdout.starts_with("workbay\n  older at "), "{stdout}");
}

#[test]
fn skills_list_reports_the_catalog() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["skills", "list"]));

    assert_eq!(stdout, catalog_output());
    for skill in agent::Skill::all() {
        assert!(
            stdout.contains(&skill.description()),
            "unexpected output: {stdout}"
        );
    }
}

#[test]
fn skills_list_prints_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["skills", "list", "--json"]));
    let listed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    for (entry, skill) in listed
        .as_array()
        .expect("an array")
        .iter()
        .zip(agent::Skill::all())
    {
        assert_eq!(entry["name"], serde_json::json!(skill.name));
        assert_eq!(entry["description"], serde_json::json!(skill.description()));
        assert!(entry.get("version").is_none(), "{entry}");
    }
}

#[test]
fn skills_list_rejects_the_removed_directory_flag() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "list",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert!(
        stderr.contains("unexpected argument '--dir'"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn skills_get_prints_every_guide() {
    let directory = TempDir::new().expect("temp dir");

    for skill in agent::Skill::all() {
        let stdout = success(&run_in(directory.path(), &["skills", "get", skill.name]));

        assert_eq!(stdout, skill.guide);
        assert!(!stdout.starts_with("---"), "{stdout}");
        assert!(stdout.ends_with('\n'));
    }
}

#[test]
fn skills_get_prints_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "get", "workbay", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value["name"], serde_json::json!("workbay"));
    assert_eq!(
        value["description"],
        serde_json::json!(workbay().description())
    );
    assert_eq!(value["content"], serde_json::json!(workbay().guide));
    assert!(value.get("version").is_none(), "{value}");
}

#[test]
fn skills_get_rejects_an_unknown_skill() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(directory.path(), &["skills", "get", "other"]));

    assert_eq!(
        stderr,
        "bay: unknown skill \"other\"; run bay skills list to see the bundled skills\n"
    );
}

#[test]
fn guide_without_a_stub_is_listed_and_printed_but_not_installed_or_checked() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let admin = agent::Skill::find("workbay-admin").expect("the workbay-admin guide is bundled");

    let listed = success(&run_in(directory.path(), &["skills", "list", "--json"]));
    let listed: serde_json::Value = serde_json::from_str(&listed).expect("stdout is not JSON");
    assert!(
        listed
            .as_array()
            .expect("an array")
            .iter()
            .any(|entry| entry["name"] == "workbay-admin"),
        "{listed}"
    );

    let guide = success(&run_in(
        directory.path(),
        &["skills", "get", "workbay-admin"],
    ));
    assert_eq!(guide, admin.guide);

    let guide_json = success(&run_in(
        directory.path(),
        &["skills", "get", "workbay-admin", "--json"],
    ));
    let guide_json: serde_json::Value =
        serde_json::from_str(&guide_json).expect("stdout is not JSON");
    assert_eq!(guide_json["name"], serde_json::json!("workbay-admin"));
    assert_eq!(
        guide_json["description"],
        serde_json::json!(admin.description())
    );
    assert_eq!(guide_json["content"], serde_json::json!(admin.guide));
    assert!(guide_json.get("version").is_none(), "{guide_json}");

    success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg],
    ));
    assert!(!store.join("skills").join("workbay-admin").exists());

    let status = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert!(!status.contains("workbay-admin"), "{status}");

    for command in ["update", "remove"] {
        let output = success(&run_in(
            directory.path(),
            &["skills", command, "--dir", store_arg, "--json"],
        ));
        let entries: serde_json::Value = serde_json::from_str(&output).expect("stdout is not JSON");
        assert!(
            entries
                .as_array()
                .expect("an array")
                .iter()
                .all(|entry| entry["name"] != "workbay-admin"),
            "{entries}"
        );
    }
}

#[test]
fn skills_status_reports_every_state() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = skill_path("~/store", workbay());

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output("~/store", "not installed under ~/store")
    );

    write_stub_at(&store, workbay().stub());
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output("~/store", &format!("current at {path}, revision 2"))
    );

    write_stub_at(&store, &stub_with_revision("0"));
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output(
            "~/store",
            &format!("older at {path}, revision 0 installed, revision 2 bundled")
        )
    );

    write_stub_at(&store, &stub_with_revision("9"));
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output(
            "~/store",
            &format!("newer at {path}, revision 9 installed, revision 2 bundled")
        )
    );

    write_stub_at(&store, "different");
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output(
            "~/store",
            &format!("unexpected at {path}: the file has no readable frontmatter")
        )
    );
}

#[test]
fn skills_status_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    write_stub_at(&store, workbay().stub());

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg, "--json"],
    ));
    let reported: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(reported[0]["name"], serde_json::json!("workbay"));
    assert_eq!(
        reported[0]["path"],
        serde_json::json!(skill_path(store_arg, workbay()))
    );
    assert_eq!(reported[0]["state"], serde_json::json!("current"));
    assert_eq!(
        reported[0]["installed_revision"],
        serde_json::json!(workbay().revision())
    );
    assert_eq!(
        reported[0]["bundled_revision"],
        serde_json::json!(workbay().revision())
    );
    assert!(reported[0]["reason"].is_null(), "{reported}");
    assert_eq!(reported[1]["state"], serde_json::json!("not_installed"));
    assert!(reported[1]["installed_revision"].is_null(), "{reported}");
    assert!(reported[1]["reason"].is_null(), "{reported}");
    assert_eq!(
        reported[1]["bundled_revision"],
        serde_json::json!(
            agent::Skill::find("working-in-a-bay")
                .expect("the conduct skill is bundled")
                .revision()
        )
    );

    write_stub_at(&store, "different");
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg, "--json"],
    ));
    let reported: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(reported[0]["state"], serde_json::json!("unexpected"));
    assert_eq!(
        reported[0]["reason"],
        serde_json::json!("the file has no readable frontmatter")
    );
}

#[test]
fn skills_install_writes_the_stubs_and_is_idempotent() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg],
    ));
    assert_eq!(stdout, install_output("~/store", true));
    for skill in agent::Skill::stubbed() {
        assert_eq!(
            fs::read_to_string(store.join("skills").join(skill.name).join("SKILL.md"))
                .expect("reads the skill"),
            skill.stub()
        );
    }
    assert!(
        !store.join("skills").join("workbay-admin").exists(),
        "the guide with no stub was installed"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg],
    ));
    assert_eq!(stdout, install_output("~/store", false));
}

#[test]
fn skills_install_refuses_to_replace_a_different_file() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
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
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        "different"
    );
}

#[test]
fn skills_install_refuses_an_older_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("0"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: the workbay skill at {} is revision 0, older than the bundled revision {}; run bay skills update --dir {} to refresh it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        stub_with_revision("0")
    );
}

#[test]
fn skills_install_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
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
}

#[test]
fn skills_install_replaces_an_empty_directory_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, install_output("~/store", true));
    assert!(path.is_file());
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[cfg(unix)]
#[test]
fn skills_install_replaces_a_dangling_link_with_force() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let target = directory
        .path()
        .join("dotfiles")
        .join("missing")
        .join("SKILL.md");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, install_output("~/store", true));
    assert_eq!(
        fs::read_to_string(&path).expect("reads the skill"),
        workbay().stub()
    );
    assert!(
        fs::symlink_metadata(&path)
            .expect("reads the path")
            .file_type()
            .is_file(),
        "the dangling link was not replaced with a regular file"
    );
    assert!(
        !target.exists(),
        "the link was followed into a missing target"
    );
}

#[test]
fn skills_install_refuses_a_directory_that_holds_another_file() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");
    fs::write(path.join("notes.md"), "notes").expect("writes a file beside the path");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert!(
        stderr.starts_with(&format!("bay: writing skill {}: ", path.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(stderr.contains("Directory not empty"), "{stderr}");
    assert!(path.join("notes.md").is_file());
}

#[test]
fn skills_install_replaces_a_different_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, install_output("~/store", true));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn skills_install_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg, "--json"],
    ));
    let installed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    for (entry, skill) in installed
        .as_array()
        .expect("an array")
        .iter()
        .zip(agent::Skill::stubbed())
    {
        assert_eq!(entry["name"], serde_json::json!(skill.name));
        assert_eq!(entry["revision"], serde_json::json!(skill.revision()));
        assert_eq!(entry["changed"], serde_json::json!(true));
        assert!(entry.get("version").is_none(), "{entry}");
    }
}

#[test]
fn skills_install_uses_the_home_directory_by_default() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["skills", "install"]));

    assert_eq!(stdout, install_output("~/.agents", true));
    assert!(
        directory
            .path()
            .join(".agents/skills/workbay/SKILL.md")
            .is_file()
    );
    assert!(
        directory
            .path()
            .join(".agents/skills/working-in-a-bay/SKILL.md")
            .is_file()
    );

    success(&run_in(directory.path(), &["create", "fix-retry"]));
}

#[test]
fn skills_install_rejects_a_relative_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["skills", "install", "--dir", "store"],
    ));

    assert_eq!(stderr, "bay: --dir must be an absolute path: store\n");
    assert!(
        !directory.path().join("store").exists(),
        "a relative skill directory was written"
    );
}

#[test]
fn skills_install_requires_home_for_the_default_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(directory.path(), &["skills", "install"]));

    assert_eq!(
        stderr,
        "bay: the skill store uses ~ but HOME is not set to an absolute path\n"
    );
}
