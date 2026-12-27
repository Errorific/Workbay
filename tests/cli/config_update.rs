use std::fs;
use std::process::Command;

use tempfile::TempDir;

use crate::support::*;

/// Names of temporary files left beside `path` by `bay config update`.
fn temp_siblings(path: &std::path::Path) -> Vec<String> {
    let parent = path.parent().expect("path has a parent");
    let file_name = path
        .file_name()
        .expect("path has a file name")
        .to_string_lossy();
    let prefix = format!(".{file_name}.");

    fs::read_dir(parent)
        .expect("reads the directory")
        .map(|entry| entry.expect("reads a directory entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&prefix) && name.ends_with(".tmp"))
        .collect()
}

#[test]
fn config_update_rewrites_the_file_with_the_template_and_keeps_settings() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        "workbays_root = \"~/bays\"\narchive_retention_days = 30\ncd_after_close = true\nproject_library = []\n",
    );
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "update"]));
    assert_eq!(stdout, format!("updated {}\n", path.display()));

    let updated = fs::read_to_string(&path).expect("reads the updated config");
    assert!(updated.starts_with("# Workbay user configuration.\n"));
    assert!(updated.contains("workbays_root = \"~/bays\"\n"));
    assert!(updated.contains("archive_retention_days = 30\n"));
    assert!(updated.contains("cd_after_close = true\n"));
    assert!(updated.contains("project_library = []\n"));
    assert!(updated.contains("# library_update_threads = 5\n"));
    assert!(!updated.contains("# workbays_root ="));

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["set"],
        serde_json::json!([
            "workbays_root",
            "archive_retention_days",
            "project_library",
            "cd_after_close"
        ])
    );
    assert_eq!(value["config"]["project_library"], serde_json::json!([]));
}

#[test]
fn config_update_replaces_comments_and_keeps_unknown_settings() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        "# a personal note\nprobe = \"keep\"\n[future]\nlevel = 2\n",
    );
    let path = config_path(directory.path());

    success(&run_in(directory.path(), &["config", "update"]));

    let updated = fs::read_to_string(&path).expect("reads the updated config");
    assert!(!updated.contains("a personal note"));
    assert!(updated.contains(
        "# Settings this version of bay does not recognise. bay config update keeps\n# them so a newer setting is not lost.\n"
    ));
    assert!(updated.ends_with("probe = \"keep\"\n\n[future]\nlevel = 2\n"));
}

#[test]
fn config_update_writes_the_same_file_again_and_reports_the_path_as_json() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let path = config_path(directory.path());
    success(&run_in(directory.path(), &["config", "update"]));
    let updated = fs::read_to_string(&path).expect("reads the updated config");

    let stdout = success(&run_in(directory.path(), &["config", "update", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value, serde_json::json!({ "path": path }));
    assert_eq!(
        fs::read_to_string(&path).expect("reads the updated config"),
        updated,
        "updating twice changed the file"
    );
    assert!(
        temp_siblings(&path).is_empty(),
        "a temporary file was left behind"
    );
}

#[test]
fn config_update_keeps_library_order_and_entry_fields() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        "[[project_library]]\npath = \"~/z\"\n[[project_library]]\npath = \"~/a\"\nextra = 7\n",
    );

    success(&run_in(directory.path(), &["config", "update"]));

    let updated = fs::read_to_string(config_path(directory.path())).expect("reads config");
    let z = updated
        .find("path = \"~/z\"")
        .expect("the first library is missing");
    let a = updated
        .find("path = \"~/a\"")
        .expect("the second library is missing");
    assert!(z < a, "the library order changed:\n{updated}");
    assert!(
        updated.contains("extra = 7\n"),
        "the library field was lost:\n{updated}"
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["config"]["project_library"],
        serde_json::json!([
            directory.path().join("z").to_string_lossy(),
            directory.path().join("a").to_string_lossy()
        ])
    );
}

#[test]
fn config_update_print_prints_without_writing_the_file() {
    let directory = TempDir::new().expect("temp dir");
    let original = "workbays_root = \"/mnt/bays\"\n";
    write_config(directory.path(), original);

    let stdout = success(&run_in(directory.path(), &["config", "update", "--print"]));

    assert!(stdout.starts_with("# Workbay user configuration.\n"));
    assert!(stdout.contains("workbays_root = \"/mnt/bays\"\n"));
    assert!(
        stdout.ends_with("# [[project_library]]\n# path = \"~/src\"\n"),
        "unexpected printed config: {stdout}"
    );
    assert_eq!(
        fs::read_to_string(config_path(directory.path())).expect("reads config"),
        original,
        "--print changed the configuration file"
    );
    assert!(
        temp_siblings(&config_path(directory.path())).is_empty(),
        "a temporary file was left behind"
    );
}

#[test]
fn config_update_print_json_puts_the_config_in_a_string_field() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");

    let printed = success(&run_in(directory.path(), &["config", "update", "--print"]));
    let stdout = success(&run_in(
        directory.path(),
        &["config", "update", "--print", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({ "config": printed }),
        "the JSON did not carry the rendered config string"
    );
}

#[test]
fn config_update_writes_to_the_output_file_and_reports_it_as_json() {
    let directory = TempDir::new().expect("temp dir");
    let original = "cd_after_restore = true\n";
    write_config(directory.path(), original);
    let target = directory.path().join("updated.toml");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "config",
            "update",
            "--output-file",
            target.to_str().expect("target is UTF-8"),
            "--json",
        ],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value, serde_json::json!({ "path": target }));
    let written = fs::read_to_string(&target).expect("reads the output file");
    assert!(written.contains("cd_after_restore = true\n"));
    assert_eq!(
        fs::read_to_string(config_path(directory.path())).expect("reads config"),
        original,
        "--output-file changed the configuration file"
    );
}

#[test]
fn config_update_refuses_a_missing_output_directory() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let missing = directory.path().join("missing");
    let target = missing.join("updated.toml");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "config",
            "update",
            "--output-file",
            target.to_str().expect("target is UTF-8"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: config directory {} does not exist; create it before writing the configuration\n",
            missing.display()
        )
    );
    assert!(!missing.exists(), "the missing directory was created");
}

#[test]
fn config_update_refuses_print_and_output_file_together() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let target = directory.path().join("updated.toml");

    let output = run_in(
        directory.path(),
        &[
            "config",
            "update",
            "--print",
            "--output-file",
            target.to_str().expect("target is UTF-8"),
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    assert!(
        stderr.contains("cannot be used with"),
        "unexpected stderr: {stderr}"
    );
    assert!(!target.exists(), "the output file was created");
}

#[test]
fn config_update_reports_a_missing_config_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let target = directory.path().join("updated.toml");
    let target = target.to_str().expect("target is UTF-8");
    for arguments in [
        vec!["config", "update"],
        vec!["config", "update", "--print"],
        vec!["config", "update", "--output-file", target],
    ] {
        let stderr = failure(&run_in(directory.path(), &arguments));

        assert_eq!(
            stderr,
            format!(
                "bay: config file {} does not exist; run bay config init first\n",
                path.display()
            )
        );
    }
}

#[test]
fn config_update_refuses_invalid_config_before_writing_or_printing() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let invalid = "this is not toml\n";
    write_config(directory.path(), invalid);
    for arguments in [
        vec!["config", "update"],
        vec!["config", "update", "--print"],
        vec!["config", "update", "--print", "--json"],
    ] {
        let stderr = failure(&run_in(directory.path(), &arguments));
        assert!(
            stderr.starts_with(&format!("bay: parsing config file {}", path.display())),
            "unexpected stderr: {stderr}"
        );
    }
    assert_eq!(
        fs::read_to_string(&path).expect("reads config"),
        invalid,
        "an invalid configuration was replaced"
    );

    let invalid_setting = "archive_retention_days = 0\n";
    write_config(directory.path(), invalid_setting);
    let stderr = failure(&run_in(directory.path(), &["config", "update"]));
    assert_eq!(
        stderr,
        "bay: archive_retention_days must be a positive number of days\n"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("reads config"),
        invalid_setting,
        "a configuration with an invalid setting was replaced"
    );
}

#[cfg(unix)]
#[test]
fn config_update_refuses_a_symlinked_config_and_print_reads_it() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let real = directory.path().join("real.toml");
    let original = "cd_after_create = true\n";
    fs::write(&real, original).expect("writes the real config");
    let path = config_path(directory.path());
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    symlink(&real, &path).expect("creates the symlink");

    let stderr = failure(&run_in(directory.path(), &["config", "update"]));
    assert_eq!(
        stderr,
        format!(
            "bay: config file {} is a symbolic link; bay config update will not replace it\n",
            path.display()
        )
    );
    assert!(
        fs::symlink_metadata(&path)
            .expect("reads the link")
            .file_type()
            .is_symlink(),
        "the symlink was replaced by a regular file"
    );
    assert_eq!(
        fs::read_to_string(&real).expect("reads the real config"),
        original
    );

    let stdout = success(&run_in(directory.path(), &["config", "update", "--print"]));
    assert!(stdout.contains("cd_after_create = true\n"));
    assert_eq!(
        fs::read_to_string(&real).expect("reads the real config"),
        original
    );
}

#[cfg(unix)]
#[test]
fn config_update_refuses_a_symlinked_output_file() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let real = directory.path().join("real.toml");
    fs::write(&real, "untouched\n").expect("writes the real output file");
    let target = directory.path().join("updated.toml");
    symlink(&real, &target).expect("creates the symlink");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "config",
            "update",
            "--output-file",
            target.to_str().expect("target is UTF-8"),
        ],
    ));
    assert_eq!(
        stderr,
        format!(
            "bay: config file {} is a symbolic link; bay config update will not replace it\n",
            target.display()
        )
    );
    assert_eq!(
        fs::read_to_string(&real).expect("reads the real output file"),
        "untouched\n"
    );
}

#[cfg(unix)]
#[test]
fn config_update_preserves_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let path = config_path(directory.path());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("sets permissions");

    success(&run_in(directory.path(), &["config", "update"]));

    let mode = fs::metadata(&path)
        .expect("reads metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o640, "the file permissions changed");
}

#[test]
fn config_update_reports_a_missing_configuration_directory() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("HOME")
        .args(["config", "update"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        failure(&output),
        "bay: cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME\n"
    );
}

#[test]
fn config_update_keeps_unknown_top_level_settings_out_of_library_tables() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        "future_setting = true\nextra = 1\n[future]\nlevel = 2\n[[project_library]]\npath = \"~/src\"\nextra = 7\n",
    );

    success(&run_in(directory.path(), &["config", "update"]));

    let updated = fs::read_to_string(config_path(directory.path())).expect("reads config");
    let table: toml::Table =
        toml::from_str(&updated).expect("the updated config is not valid TOML");
    assert_eq!(
        table.get("future_setting"),
        Some(&toml::Value::Boolean(true))
    );
    assert_eq!(table.get("extra"), Some(&toml::Value::Integer(1)));
    assert_eq!(
        table
            .get("future")
            .and_then(toml::Value::as_table)
            .and_then(|future| future.get("level")),
        Some(&toml::Value::Integer(2))
    );

    let libraries = table
        .get("project_library")
        .and_then(toml::Value::as_array)
        .expect("project_library is an array");
    assert_eq!(libraries.len(), 1);
    let library = libraries[0].as_table().expect("a library entry is a table");
    assert_eq!(
        library.get("path").and_then(toml::Value::as_str),
        Some("~/src")
    );
    assert_eq!(library.get("extra"), Some(&toml::Value::Integer(7)));
}

#[test]
fn config_update_removes_its_temporary_file_when_replacing_fails() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let target = directory.path().join("target");
    fs::create_dir(&target).expect("creates a directory where the output file goes");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "config",
            "update",
            "--output-file",
            target.to_str().expect("target is UTF-8"),
        ],
    ));

    assert!(
        stderr.starts_with(&format!("bay: writing config file {}: ", target.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(
        temp_siblings(&target).is_empty(),
        "a temporary file was left behind after the failed replace"
    );
    assert!(target.is_dir(), "the target directory was changed");
}
