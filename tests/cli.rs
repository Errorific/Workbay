use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// Runs `bay` with its configuration and home directory pointed at
/// `directory`, so no test can read or write the real user configuration, home
/// directory, or workbays.
fn run_in(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bay"))
        .env("XDG_CONFIG_HOME", directory)
        .env("HOME", directory)
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

/// Runs `bay` with an absolute `XDG_CONFIG_HOME` and no home directory,
/// inside `directory`, so a path that is wrongly treated as relative is
/// visible.
fn run_without_home(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bay"))
        .current_dir(directory)
        .env("XDG_CONFIG_HOME", directory)
        .env_remove("HOME")
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

fn config_path(directory: &Path) -> PathBuf {
    directory.join("workbay").join("config.toml")
}

fn workbays_root(directory: &Path) -> PathBuf {
    directory.join("workbays")
}

fn write_config(directory: &Path, text: &str) {
    let path = config_path(directory);
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(path, text).expect("writes file");
}

fn success(output: &Output) -> String {
    assert!(
        output.status.success(),
        "bay failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).expect("stdout is not UTF-8")
}

fn failure(output: &Output) -> String {
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8")
}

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
            "config file: {} (not found, using defaults)\nworkbays_root: {}\n",
            path.display(),
            workbays_root(directory.path()).display()
        )
    );
    assert!(!path.exists(), "reading created the config file");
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
            "config": {
                "workbays_root": workbays_root(directory.path()),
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
            "config file: {}\nworkbays_root: {}\n",
            path.display(),
            workbays_root(directory.path()).display()
        )
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": path,
            "present": true,
            "config": {
                "workbays_root": workbays_root(directory.path()),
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
        stdout.ends_with("workbays_root: /mnt/workbays\n"),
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
            "config file: {} (not found, using defaults)\nworkbays_root: ~/workbays (unexpanded: HOME is not set to an absolute path)\n",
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
            "config": {
                "workbays_root": "~/workbays",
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
            "config file: {} (not found, using defaults)\nworkbays_root: {}\n",
            directory
                .path()
                .join(".config")
                .join("workbay")
                .join("config.toml")
                .display(),
            workbays_root(directory.path()).display()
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
    assert_eq!(manifest["slug"], serde_json::json!("fix-retry"));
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
fn create_prints_the_created_bay_as_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(
        directory.path(),
        &["create", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value["path"],
        serde_json::json!(workbays_root(directory.path()).join("fix-retry"))
    );
    assert_eq!(value["version"], serde_json::json!(1));
    assert_eq!(value["slug"], serde_json::json!("fix-retry"));
    assert!(value["created_at"].is_string());
    assert_eq!(
        value.as_object().expect("an object").len(),
        4,
        "unexpected fields: {value}"
    );
}

#[test]
fn create_uses_the_configured_root() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("custom");
    write_config(
        directory.path(),
        &format!("workbays_root = \"{}\"\n", root.display()),
    );

    let stdout = success(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/custom/fix-retry\n");
    assert!(root.join("fix-retry").join("workbay.json").is_file());
}

#[test]
fn create_expands_a_tilde_root() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "workbays_root = \"~/bays\"\n");

    let stdout = success(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/bays/fix-retry\n");
    assert!(
        directory
            .path()
            .join("bays")
            .join("fix-retry")
            .join("workbay.json")
            .is_file()
    );
}

#[test]
fn create_rejects_a_relative_root() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "workbays_root = \"bays\"\n");

    let stderr = failure(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(
        stderr,
        "bay: workbays_root must be an absolute path: bays\n"
    );
    assert!(!directory.path().join("bays").exists());
}

#[test]
fn create_refuses_an_existing_bay() {
    let directory = TempDir::new().expect("temp dir");
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::create_dir_all(&bay).expect("creates the bay directory");
    fs::write(bay.join("notes.md"), "work in progress").expect("writes a file");

    let stderr = failure(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot create a bay at {}: already exists\n",
            bay.display()
        )
    );
    assert_eq!(
        fs::read_to_string(bay.join("notes.md")).expect("reads"),
        "work in progress",
        "the existing directory was modified"
    );
    assert!(!bay.join("workbay.json").exists());
}

#[test]
fn create_rejects_an_invalid_slug() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(directory.path(), &["create", "Fix-Retry"]));

    assert_eq!(
        stderr,
        "bay: invalid slug \"Fix-Retry\": use lowercase letters, digits and hyphens, starting and ending with a letter or digit, at most 64 characters\n"
    );
    assert!(
        !workbays_root(directory.path()).exists(),
        "an invalid slug created the workbays directory"
    );
}

#[test]
fn create_fails_without_a_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(
        directory.path(),
        &["create", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: workbays_root uses ~ but HOME is not set to an absolute path\n"
    );
    assert!(!workbays_root(directory.path()).exists());
    assert!(
        !directory.path().join("~").exists(),
        "an unexpanded ~ was used as a relative path"
    );
}

#[test]
fn create_rejects_a_tilde_user_root() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "workbays_root = \"~woba/bays\"\n");

    let stderr = failure(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(
        stderr,
        "bay: workbays_root supports a leading ~, not ~user: ~woba/bays\n"
    );
    assert!(!directory.path().join("bays").exists());
}

#[test]
fn create_rejects_an_empty_root() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "workbays_root = \"\"\n");

    let stderr = failure(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stderr, "bay: workbays_root must not be empty\n");
}

#[test]
fn create_rejects_a_slug_that_would_escape_the_root() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(directory.path(), &["create", "../escape"]));

    assert!(
        stderr.starts_with("bay: invalid slug \"../escape\":"),
        "unexpected stderr: {stderr}"
    );
    assert!(!directory.path().join("escape").exists());
}
