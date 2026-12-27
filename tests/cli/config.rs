use std::fs;
use std::process::Command;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn version_prints_name_and_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .arg("--version")
        .output()
        .expect("failed to run bay");

    assert_eq!(
        success(&output),
        format!("bay {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn config_show_reports_an_absent_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "show"]));

    assert_eq!(
        stdout,
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root (default): {}\narchive_retention_days (default): 30\nproject_library (default): (none)\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            path.display(),
            workbays_root(directory.path()).display(),
            directory.path().display()
        )
    );
    assert!(!path.exists(), "reading created the config file");
}

#[test]
fn config_show_reports_the_installed_skill_check() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = false\n");

    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert!(
        stdout.ends_with("\ncheck_installed_skills (set): false\n"),
        "unexpected stdout: {stdout}"
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["set"], serde_json::json!(["check_installed_skills"]));
    assert_eq!(
        value["config"]["check_installed_skills"],
        serde_json::json!(false)
    );
}

#[test]
fn config_init_documents_the_installed_skill_check() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    success(&run_in(directory.path(), &["config", "init"]));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.contains("# check_installed_skills = false\n"),
        "unexpected seeded content: {seeded}"
    );
    assert!(
        seeded.contains("bay skills list, status, get, install, update, and remove"),
        "the seeded file does not say what the setting does not govern: {seeded}"
    );
}

#[test]
fn config_show_reports_the_resolved_file_as_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": config_path(directory.path()),
            "present": false,
            "set": [],
            "config": {
                "workbays_root": workbays_root(directory.path()),
                "archive_retention_days": 30,
                "project_library": [],
                "library_update_threads": 5,
                "library_update_failure_threshold": 4,
                "cd_after_create": false,
                "cd_after_restore": false,
                "cd_after_close": true,
                "cd_after_close_target": directory.path(),
                "check_installed_skills": true,
            },
        })
    );
}

#[test]
fn config_show_reports_a_present_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    success(&run_in(directory.path(), &["config", "init"]));

    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert_eq!(
        stdout,
        format!(
            "config file: {}\nworkbays_root (default): {}\narchive_retention_days (default): 30\nproject_library (default): (none)\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            path.display(),
            workbays_root(directory.path()).display(),
            directory.path().display()
        )
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": path,
            "present": true,
            "set": [],
            "config": {
                "workbays_root": workbays_root(directory.path()),
                "archive_retention_days": 30,
                "project_library": [],
                "library_update_threads": 5,
                "library_update_failure_threshold": 4,
                "cd_after_create": false,
                "cd_after_restore": false,
                "cd_after_close": true,
                "cd_after_close_target": directory.path(),
                "check_installed_skills": true,
            },
        })
    );
}

#[test]
fn config_show_reports_a_configured_root() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "workbays_root = \"/mnt/workbays\"\n");

    let stdout = success(&run_in(directory.path(), &["config", "show"]));

    assert!(
        stdout.ends_with(&format!(
            "workbays_root (set): /mnt/workbays\narchive_retention_days (default): 30\nproject_library (default): (none)\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            directory.path().display()
        )),
        "unexpected stdout: {stdout}"
    );
}

#[test]
fn config_show_without_home_reports_the_default_root_unexpanded() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_without_home(directory.path(), &["config", "show"]));

    assert_eq!(
        stdout,
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root (default): ~/workbays (unexpanded: HOME is not set to an absolute path)\narchive_retention_days (default): 30\nproject_library (default): (none)\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): ~ (unexpanded: HOME is not set to an absolute path)\ncheck_installed_skills (default): true\n",
            path.display()
        )
    );

    let stdout = success(&run_without_home(
        directory.path(),
        &["config", "show", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": path,
            "present": false,
            "set": [],
            "config": {
                "workbays_root": "~/workbays",
                "archive_retention_days": 30,
                "project_library": [],
                "library_update_threads": 5,
                "library_update_failure_threshold": 4,
                "cd_after_create": false,
                "cd_after_restore": false,
                "cd_after_close": true,
                "cd_after_close_target": "~",
                "check_installed_skills": true,
            },
        })
    );
}

#[test]
fn config_show_falls_back_to_the_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env("HOME", directory.path())
        .args(["config", "show"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        success(&output),
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root (default): {}\narchive_retention_days (default): 30\nproject_library (default): (none)\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            directory
                .path()
                .join(".config")
                .join("workbay")
                .join("config.toml")
                .display(),
            workbays_root(directory.path()).display(),
            directory.path().display()
        )
    );
}

#[test]
fn config_show_fails_without_a_configuration_directory() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("HOME")
        .args(["config", "show"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        failure(&output),
        "bay: cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME\n"
    );
}

#[test]
fn config_show_ignores_a_relative_home() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env("HOME", ".")
        .args(["config", "show"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        failure(&output),
        "bay: cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME\n"
    );
}

#[test]
fn config_init_reports_the_created_path_as_json() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "init", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value, serde_json::json!({ "path": path }));
    assert!(path.exists());
}

#[test]
fn config_init_seeds_a_usable_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "init"]));
    assert_eq!(stdout, format!("created {}\n", path.display()));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.starts_with("# Workbay user configuration.\n"),
        "unexpected seeded content: {seeded}"
    );

    // The seeded file must load: show reports it as present without complaint.
    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert!(
        stdout.starts_with(&format!("config file: {}\n", path.display())),
        "unexpected stdout: {stdout}"
    );
}

#[test]
fn config_init_refuses_to_overwrite() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    success(&run_in(directory.path(), &["config", "init"]));

    let stderr = failure(&run_in(directory.path(), &["config", "init"]));

    assert_eq!(
        stderr,
        format!("bay: config file {} already exists\n", path.display())
    );
}

#[test]
fn config_show_names_the_file_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(&path, "this is not toml\n").expect("writes file");

    let stderr = failure(&run_in(directory.path(), &["config", "show"]));

    // A parse error carries the TOML source location, so it spans several
    // lines. The path is on the first one and the rest is the snippet, whose
    // wording and layout come from the pinned TOML parser rather than from
    // bay. Expect this assertion to break on a parser upgrade, and to be
    // correct once the expected text is updated.
    assert_eq!(
        stderr,
        format!(
            "bay: parsing config file {}: TOML parse error at line 1, column 6\n  |\n1 | this is not toml\n  |      ^\nkey with no value, expected `=`\n\n",
            path.display()
        )
    );
}

#[test]
fn create_writes_the_bay_and_its_manifest() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");

    let bay = workbays_root(directory.path()).join("fix-retry");
    assert!(bay.is_dir(), "the bay directory was not created");
    let text = fs::read_to_string(bay.join("workbay.json")).expect("the manifest was not created");
    let manifest: serde_json::Value =
        serde_json::from_str(&text).expect("the manifest is not JSON");

    assert_eq!(manifest["version"], serde_json::json!(1));
    assert!(
        manifest.get("slug").is_none(),
        "the manifest stored the bay's name: {manifest}"
    );
    assert!(manifest.get("archived_at").is_none());
    let created_at = manifest["created_at"]
        .as_str()
        .expect("created_at is a string");
    let parsed: jiff::Timestamp = created_at.parse().expect("created_at is a timestamp");
    assert_eq!(
        parsed.to_string(),
        created_at,
        "created_at is not canonical"
    );
    assert!(
        !bay.join(".workbay.json.tmp").exists(),
        "a temporary manifest was left behind"
    );
}

#[test]
fn config_init_documents_archive_retention() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    success(&run_in(directory.path(), &["config", "init"]));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.contains("# archive_retention_days = 30\n"),
        "unexpected seeded content: {seeded}"
    );
    assert!(
        seeded.contains("How many days bay prune keeps archived bays"),
        "the seeded file does not explain the setting: {seeded}"
    );
}

#[test]
fn config_show_reports_library_update_settings_in_both_forms() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        "library_update_threads = 2\nlibrary_update_failure_threshold = 3\n",
    );

    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert!(
        stdout.contains(
            "library_update_threads (set): 2\nlibrary_update_failure_threshold (set): 3\n"
        ),
        "unexpected stdout: {stdout}"
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["set"],
        serde_json::json!(["library_update_threads", "library_update_failure_threshold"])
    );
    assert_eq!(
        value["config"]["library_update_threads"],
        serde_json::json!(2)
    );
    assert_eq!(
        value["config"]["library_update_failure_threshold"],
        serde_json::json!(3)
    );
}

#[test]
fn config_show_rejects_invalid_library_update_counts() {
    for (setting, message) in [
        (
            "library_update_threads",
            "bay: library_update_threads must be a positive integer\n",
        ),
        (
            "library_update_failure_threshold",
            "bay: library_update_failure_threshold must be a positive integer\n",
        ),
    ] {
        let directory = TempDir::new().expect("temp dir");
        write_config(directory.path(), &format!("{setting} = 0\n"));

        let stderr = failure(&run_in(directory.path(), &["config", "show"]));

        assert_eq!(stderr, message);
    }
}

#[test]
fn config_init_documents_library_update_settings() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    success(&run_in(directory.path(), &["config", "init"]));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.contains("# library_update_threads = 5\n"),
        "unexpected seeded content: {seeded}"
    );
    assert!(
        seeded.contains("# library_update_failure_threshold = 4\n"),
        "unexpected seeded content: {seeded}"
    );
    assert!(
        seeded.contains("--threads overrides it for one run"),
        "the seeded file does not explain the threads override: {seeded}"
    );
    assert!(
        seeded.contains("--continue-on-failure disables the abort for one run"),
        "the seeded file does not explain continue-on-failure: {seeded}"
    );
}
