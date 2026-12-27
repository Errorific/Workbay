use super::*;
use std::ffi::OsString;
use std::fs;
use tempfile::TempDir;

const HOME: &str = "/home/woba";

fn path_in(directory: &Path) -> PathBuf {
    directory.join(APP_DIRECTORY).join(FILE_NAME)
}

fn home() -> Option<OsString> {
    Some(OsString::from(HOME))
}

fn write_config(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(path, text).expect("writes file");
}

#[test]
fn xdg_config_home_is_used_when_absolute() {
    let path = path_from(
        Some(OsString::from("/xdg/config")),
        Some(OsString::from("/home/woba")),
    )
    .expect("resolves");

    assert_eq!(path, PathBuf::from("/xdg/config/workbay/config.toml"));
}

#[test]
fn xdg_config_home_is_ignored_when_relative() {
    let path = path_from(
        Some(OsString::from("config")),
        Some(OsString::from("/home/woba")),
    )
    .expect("resolves");

    assert_eq!(
        path,
        PathBuf::from("/home/woba/.config/workbay/config.toml")
    );
}

#[test]
fn xdg_config_home_is_ignored_when_empty() {
    let path =
        path_from(Some(OsString::new()), Some(OsString::from("/home/woba"))).expect("resolves");

    assert_eq!(
        path,
        PathBuf::from("/home/woba/.config/workbay/config.toml")
    );
}

#[test]
fn home_is_used_when_xdg_config_home_is_unset() {
    let path = path_from(None, Some(OsString::from("/home/woba"))).expect("resolves");

    assert_eq!(
        path,
        PathBuf::from("/home/woba/.config/workbay/config.toml")
    );
}

#[test]
fn home_is_ignored_when_empty() {
    let error = path_from(None, Some(OsString::new())).expect_err("fails");

    assert!(matches!(error, Error::NoConfigDirectory));
}

#[test]
fn home_is_ignored_when_relative() {
    let error = path_from(None, Some(OsString::from("."))).expect_err("fails");

    assert!(matches!(error, Error::NoConfigDirectory));
}

#[test]
fn missing_config_directory_is_an_error() {
    let error = path_from(None, None).expect_err("fails");

    assert!(matches!(error, Error::NoConfigDirectory));
}

#[test]
fn absent_file_uses_the_default_root() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert!(!resolved.present);
    assert_eq!(resolved.path, path);
    assert_eq!(
        resolved.config.workbays_root,
        PathBuf::from(HOME).join("workbays")
    );
}

#[test]
fn default_root_is_kept_unexpanded_without_a_usable_home() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    for unusable in [None, Some(OsString::new()), Some(OsString::from("."))] {
        let resolved = load_from(path.clone(), unusable).expect("loads");

        assert_eq!(resolved.config.workbays_root, PathBuf::from("~/workbays"));
        assert!(matches!(
            resolved.config.absolute_workbays_root(),
            Err(Error::NoHomeForSetting {
                setting: WORKBAYS_ROOT_SETTING
            })
        ));
    }
}

#[test]
fn configured_absolute_root_ignores_an_unusable_home() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"/mnt/workbays\"\n");

    let resolved = load_from(path, None).expect("loads");

    assert_eq!(
        resolved.config.absolute_workbays_root().expect("absolute"),
        Path::new("/mnt/workbays")
    );
}

#[test]
fn configured_root_is_used_as_is() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"/mnt/workbays\"\n");

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(
        resolved.config.workbays_root,
        PathBuf::from("/mnt/workbays")
    );
}

#[test]
fn tilde_in_a_configured_root_expands_against_home() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"~/bays\"\n");

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(
        resolved.config.workbays_root,
        PathBuf::from("/home/woba/bays")
    );
}

#[test]
fn a_bare_tilde_is_the_home_directory() {
    let expanded =
        setting_path(PathBuf::from("~"), WORKBAYS_ROOT_SETTING, home()).expect("expands");

    assert_eq!(expanded, PathBuf::from(HOME));
    assert_eq!(
        expanded.as_os_str(),
        OsString::from(HOME),
        "a bare ~ gained a separator"
    );
}

#[test]
fn tilde_is_kept_when_home_is_unusable() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"~/bays\"\n");

    let resolved = load_from(path, None).expect("loads");

    assert_eq!(resolved.config.workbays_root, PathBuf::from("~/bays"));
    assert!(matches!(
        resolved.config.absolute_workbays_root(),
        Err(Error::NoHomeForSetting {
            setting: WORKBAYS_ROOT_SETTING
        })
    ));
}

#[test]
fn empty_root_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"\"\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathEmpty {
            setting: WORKBAYS_ROOT_SETTING
        }
    ));
}

#[test]
fn tilde_user_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"~woba/bays\"\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathUnsupportedTilde {
            setting: WORKBAYS_ROOT_SETTING,
            ..
        }
    ));
}

#[test]
fn relative_root_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"bays\"\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathNotAbsolute {
            setting: WORKBAYS_ROOT_SETTING,
            ..
        }
    ));
}

#[test]
fn absent_configured_setting_falls_back_to_the_default_root() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "not_a_setting = \"value\"\n");

    let resolved = load_from(path, home()).expect("loads");

    assert!(resolved.present);
    assert_eq!(
        resolved.config.workbays_root,
        PathBuf::from(HOME).join("workbays")
    );
}

#[test]
fn describe_names_the_resolved_root_and_an_empty_library() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert_eq!(
        resolved.describe(),
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root (default): /home/woba/workbays\narchive_retention_days (default): 30\nproject_library (default): (none)\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): /home/woba\ncheck_installed_skills (default): true",
            path.display()
        )
    );
}

#[test]
fn invalid_toml_names_the_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "this is not toml\n");

    let error = load_from(path.clone(), home()).expect_err("fails");

    match error {
        Error::ParseConfig { path: reported, .. } => assert_eq!(reported, path),
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn unreadable_file_is_an_error() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    fs::create_dir_all(&path).expect("creates a directory at the config path");

    let error = load_from(path.clone(), home()).expect_err("fails");

    assert!(matches!(error, Error::ReadConfig { path: reported, .. } if reported == path));
}

#[test]
fn seeding_fails_when_the_directory_cannot_be_created() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    fs::write(directory.path().join(APP_DIRECTORY), "not a directory")
        .expect("writes a file where the directory belongs");

    let error = seed_at(&path).expect_err("fails");

    assert!(matches!(error, Error::WriteConfig { path: reported, .. } if reported == path));
}

#[test]
fn seeded_file_loads_without_error() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    seed_at(&path).expect("seeds");
    let template = template::render(&mut toml::Table::new()).expect("renders the template");
    assert_eq!(
        fs::read_to_string(&path).expect("reads the seeded file"),
        template
    );
    assert!(template.contains("workbays_root"));
    assert!(template.contains("archive_retention_days"));
    assert!(template.contains("library_update_threads"));
    assert!(template.contains("library_update_failure_threshold"));
    assert!(template.contains("[[project_library]]"));
    assert!(template.contains("cd_after_create"));
    assert!(template.contains("cd_after_restore"));
    assert!(template.contains("cd_after_close"));
    assert!(template.contains("cd_after_close_target"));
    assert!(template.contains("check_installed_skills"));

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert!(resolved.present);
    assert_eq!(
        resolved.to_json().expect("renders"),
        format!(
            "{{\n  \"path\": \"{}\",\n  \"present\": true,\n  \"set\": [],\n  \"config\": {{\n    \"workbays_root\": \"/home/woba/workbays\",\n    \"archive_retention_days\": 30,\n    \"project_library\": [],\n    \"library_update_threads\": 5,\n    \"library_update_failure_threshold\": 4,\n    \"cd_after_create\": false,\n    \"cd_after_restore\": false,\n    \"cd_after_close\": true,\n    \"cd_after_close_target\": \"/home/woba\",\n    \"check_installed_skills\": true\n  }}\n}}",
            path.display()
        )
    );
}

/// Whether an uncommented template line is a setting rather than prose.
///
/// The template's prose is comment lines too, so only a line that starts a
/// table or assigns a key can be uncommented and parsed.
fn is_setting(line: &str) -> bool {
    if line.starts_with("[[") {
        return true;
    }

    match line.split_once('=') {
        Some((key, _)) => {
            let key = key.trim();
            !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
        }
        None => false,
    }
}

#[test]
fn every_example_in_the_seeded_file_is_read_as_the_setting_it_documents() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    seed_at(&path).expect("seeds");

    // Uncommenting every example is how a person starts from the seeded file.
    // A key written below a table would be read as part of that table and be
    // silently ignored, so the examples are read back as the settings they
    // name. It transforms what seeding wrote, so the file a person starts
    // from is the file under test.
    let seeded = fs::read_to_string(&path).expect("reads the seeded file");
    let uncommented: String = seeded
        .lines()
        .map(|line| match line.strip_prefix("# ") {
            Some(setting) if is_setting(setting) => setting,
            _ => line,
        })
        .map(|line| format!("{line}\n"))
        .collect();

    for example in [
        "workbays_root = \"~/workbays\"",
        "archive_retention_days = 30",
        "library_update_threads = 5",
        "library_update_failure_threshold = 4",
        "cd_after_create = true",
        "cd_after_restore = true",
        "cd_after_close = false",
        "cd_after_close_target = \"~/scratch\"",
        "check_installed_skills = false",
        "[[project_library]]",
        "path = \"~/src\"",
    ] {
        // The whole line, because a line that was left commented still holds
        // the example after its `# ` prefix.
        assert!(
            uncommented.lines().any(|line| line == example),
            "{example} was not uncommented, so nothing here checks it"
        );
    }
    write_config(&path, &uncommented);

    let resolved = load_from(path, home()).expect("loads");

    // Neither of these is a default, so both prove the examples were read
    // rather than fallen back to from a key in the wrong table.
    assert!(resolved.config.is_set(Setting::ArchiveRetentionDays));
    assert_eq!(resolved.config.archive_retention_days(), 30);
    assert!(resolved.config.is_set(Setting::LibraryUpdateThreads));
    assert_eq!(resolved.config.library_update_threads(), 5);
    assert!(
        resolved
            .config
            .is_set(Setting::LibraryUpdateFailureThreshold)
    );
    assert_eq!(resolved.config.library_update_failure_threshold(), 4);
    assert!(resolved.config.cd_after_create());
    assert!(resolved.config.cd_after_restore());
    assert_eq!(
        resolved
            .config
            .absolute_project_library()
            .expect("absolute"),
        [PathBuf::from(HOME).join("src")]
    );
    assert_eq!(resolved.config.cd_after_close(), CloseMove::Declined);
    assert_eq!(
        resolved
            .config
            .absolute_cd_after_close_target()
            .expect("absolute"),
        PathBuf::from(HOME).join("scratch")
    );
    assert!(!resolved.config.check_installed_skills());
}

#[cfg(unix)]
#[test]
fn json_output_replaces_paths_that_are_not_text() {
    use std::os::unix::ffi::OsStrExt;

    let resolved = Resolved {
        config: Config {
            workbays_root: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/bays")),
            archive_retention_days: 30,
            project_library: vec![PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/src"))],
            library_update_threads: 5,
            library_update_failure_threshold: 4,
            cd_after_create: false,
            cd_after_restore: false,
            cd_after_close: true,
            cd_after_close_target: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/home")),
            check_installed_skills: true,
            set: BTreeSet::new(),
        },
        path: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/config.toml")),
        present: true,
    };

    let json = resolved.to_json().expect("renders");

    assert!(json.contains("/tmp/\u{fffd}/config.toml"), "{json}");
    assert!(json.contains("/tmp/\u{fffd}/bays"), "{json}");
    assert!(json.contains("/tmp/\u{fffd}/src"), "{json}");
    assert!(json.contains("/tmp/\u{fffd}/home"), "{json}");
}

#[test]
fn seeding_refuses_to_overwrite() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    seed_at(&path).expect("seeds");
    let error = seed_at(&path).expect_err("refuses");

    assert!(matches!(error, Error::ConfigExists { path: reported } if reported == path));
}

#[test]
fn absent_library_is_empty() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path, home()).expect("loads");

    assert!(
        resolved
            .config
            .absolute_project_library()
            .expect("resolves")
            .is_empty()
    );
}

#[test]
fn library_entries_keep_the_order_they_are_written_in() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(
        &path,
        "[[project_library]]\npath = \"/mnt/second\"\n\n[[project_library]]\npath = \"~/first\"\n",
    );

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(
        resolved
            .config
            .absolute_project_library()
            .expect("resolves"),
        [
            PathBuf::from("/mnt/second"),
            PathBuf::from("/home/woba/first")
        ]
    );
}

#[test]
fn library_entry_without_a_path_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(
        &path,
        "[[project_library]]\npath = \"/mnt/first\"\n\n[[project_library]]\nname = \"second\"\n",
    );

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathMissing {
            setting: PROJECT_LIBRARY_SETTING,
            number: 2
        }
    ));
}

#[test]
fn library_entry_relative_path_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "[[project_library]]\npath = \"src\"\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathNotAbsolute {
            setting: PROJECT_LIBRARY_SETTING,
            ..
        }
    ));
}

#[test]
fn library_entry_tilde_is_kept_when_home_is_unusable() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "[[project_library]]\npath = \"~/src\"\n");

    let resolved = load_from(path, None).expect("loads");

    assert!(matches!(
        resolved.config.absolute_project_library(),
        Err(Error::NoHomeForSetting {
            setting: PROJECT_LIBRARY_SETTING
        })
    ));
}

#[test]
fn describe_lists_the_library_in_order() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(
        &path,
        "[[project_library]]\npath = \"/mnt/first\"\n\n[[project_library]]\npath = \"~/second\"\n",
    );

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert_eq!(
        resolved.describe(),
        format!(
            "config file: {}\nworkbays_root (default): /home/woba/workbays\narchive_retention_days (default): 30\nproject_library (set):\n  - /mnt/first\n  - /home/woba/second\nlibrary_update_threads (default): 5\nlibrary_update_failure_threshold (default): 4\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): /home/woba\ncheck_installed_skills (default): true",
            path.display()
        )
    );
}

#[test]
fn json_lists_the_library() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "[[project_library]]\npath = \"/mnt/first\"\n");

    let resolved = load_from(path, home()).expect("loads");
    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value["config"]["project_library"],
        serde_json::json!(["/mnt/first"])
    );
}

#[test]
fn creating_leaves_the_shell_alone_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path, home()).expect("loads");

    assert!(!resolved.config.cd_after_create());
}

#[test]
fn a_configured_create_moves_the_shell() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_create = true\n");

    let resolved = load_from(path, home()).expect("loads");

    assert!(resolved.config.cd_after_create());
}

#[test]
fn a_configured_create_is_reported_by_both_forms() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_create = true\n");

    let resolved = load_from(path.clone(), home()).expect("loads");
    assert!(
        resolved
            .describe()
            .contains("\ncd_after_create (set): true\n")
    );

    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
    assert_eq!(value["config"]["cd_after_create"], serde_json::json!(true));
}

#[test]
fn creating_checks_the_installed_skills_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path, home()).expect("loads");

    assert!(resolved.config.check_installed_skills());
    assert!(!resolved.config.is_set(Setting::CheckInstalledSkills));
}

#[test]
fn a_configured_create_leaves_the_installed_skills_alone() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "check_installed_skills = false\n");

    let resolved = load_from(path, home()).expect("loads");

    assert!(!resolved.config.check_installed_skills());
    assert!(resolved.config.is_set(Setting::CheckInstalledSkills));
}

#[test]
fn a_configured_skill_check_is_reported_by_both_forms() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "check_installed_skills = false\n");

    let resolved = load_from(path.clone(), home()).expect("loads");
    assert!(
        resolved
            .describe()
            .ends_with("\ncheck_installed_skills (set): false")
    );

    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
    assert_eq!(
        value["config"]["check_installed_skills"],
        serde_json::json!(false)
    );
    assert_eq!(value["set"], serde_json::json!(["check_installed_skills"]));
}

#[test]
fn restoring_leaves_the_shell_alone_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path, home()).expect("loads");

    assert!(!resolved.config.cd_after_restore());
}

#[test]
fn a_configured_restore_moves_the_shell() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_restore = true\n");

    let resolved = load_from(path, home()).expect("loads");

    assert!(resolved.config.cd_after_restore());
}

#[test]
fn a_configured_restore_is_reported_by_both_forms() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_restore = true\n");

    let resolved = load_from(path.clone(), home()).expect("loads");
    assert!(
        resolved
            .describe()
            .contains("\ncd_after_restore (set): true\n")
    );

    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
    assert_eq!(value["config"]["cd_after_restore"], serde_json::json!(true));
}

#[test]
fn closing_moves_the_shell_by_default_without_reporting_it() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(resolved.config.cd_after_close(), CloseMove::Default);
    assert!(!resolved.config.is_set(Setting::CdAfterClose));
    assert_eq!(
        resolved
            .config
            .absolute_cd_after_close_target()
            .expect("absolute"),
        Path::new(HOME)
    );
}

#[test]
fn a_configured_close_moves_the_shell_and_reports_a_shell_it_cannot_move() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close = true\n");

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert_eq!(resolved.config.cd_after_close(), CloseMove::Requested);
    assert!(resolved.config.is_set(Setting::CdAfterClose));
    assert!(
        resolved
            .describe()
            .contains("\ncd_after_close (set): true\n")
    );
}

#[test]
fn a_declined_close_leaves_the_shell_where_it_is() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close = false\n");

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(resolved.config.cd_after_close(), CloseMove::Declined);
    assert!(
        resolved
            .describe()
            .contains("\ncd_after_close (set): false\n")
    );
}

#[test]
fn a_configured_target_does_not_ask_for_the_move() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close_target = \"/mnt/scratch\"\n");

    let resolved = load_from(path, home()).expect("loads");

    // Naming a destination says where to go, not that a shell which cannot
    // be moved is worth reporting, so the default reporting stands.
    assert_eq!(resolved.config.cd_after_close(), CloseMove::Default);
    assert!(resolved.config.is_set(Setting::CdAfterCloseTarget));
    assert!(!resolved.config.is_set(Setting::CdAfterClose));
}

#[test]
fn a_configured_close_target_expands_a_tilde() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close_target = \"~/scratch\"\n");

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert_eq!(
        resolved
            .config
            .absolute_cd_after_close_target()
            .expect("absolute"),
        PathBuf::from(HOME).join("scratch")
    );
    assert!(
        resolved
            .describe()
            .contains(&format!("\ncd_after_close_target (set): {HOME}/scratch"))
    );
}

#[test]
fn a_close_target_that_cannot_be_expanded_keeps_the_tilde_it_was_written_with() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close_target = \"~/scratch\"\n");

    let resolved = load_from(path, None).expect("loads");

    assert_eq!(
        resolved.config.cd_after_close_target(),
        PathBuf::from("~/scratch")
    );
    assert!(matches!(
        resolved.config.absolute_cd_after_close_target(),
        Err(Error::NoHomeForSetting {
            setting: CD_AFTER_CLOSE_TARGET_SETTING
        })
    ));
    assert!(
        resolved.describe().contains(
            "\ncd_after_close_target (set): ~/scratch (unexpanded: HOME is not set to an absolute path)\n"
        ),
        "{}",
        resolved.describe()
    );
}

#[test]
fn a_relative_close_target_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close_target = \"scratch\"\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathNotAbsolute {
            setting: CD_AFTER_CLOSE_TARGET_SETTING,
            ..
        }
    ));
}

#[test]
fn an_empty_close_target_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "cd_after_close_target = \"\"\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingPathEmpty {
            setting: CD_AFTER_CLOSE_TARGET_SETTING
        }
    ));
}

#[test]
fn describe_matches_each_value_with_where_it_came_from() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "workbays_root = \"/mnt/workbays\"\n");

    let resolved = load_from(path, home()).expect("loads");
    let described = resolved.describe();

    assert!(
        described.contains("\nworkbays_root (set): /mnt/workbays\n"),
        "{described}"
    );
    assert!(
        described.contains("\nproject_library (default): (none)\n"),
        "{described}"
    );
}

#[test]
fn the_json_names_the_settings_the_file_set() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(
        &path,
        "workbays_root = \"/mnt/workbays\"\ncd_after_close = false\n",
    );

    let resolved = load_from(path, home()).expect("loads");
    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");

    assert_eq!(
        value["set"],
        serde_json::json!(["workbays_root", "cd_after_close"])
    );
}

#[test]
fn the_set_marker_and_the_json_list_the_same_settings() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(
        &path,
        "workbays_root = \"/mnt/workbays\"\ncd_after_close = false\n[[project_library]]\npath = \"/mnt/src\"\n",
    );

    let resolved = load_from(path, home()).expect("loads");
    let described = resolved.describe();
    let marked: Vec<&str> = described
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter_map(|(label, _)| label.strip_suffix(" (set)"))
        .collect();
    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
    let named: Vec<&str> = value["set"]
        .as_array()
        .expect("an array")
        .iter()
        .map(|name| name.as_str().expect("a name"))
        .collect();

    assert_eq!(
        marked,
        ["workbays_root", "project_library", "cd_after_close"]
    );
    assert_eq!(marked, named);
}

#[test]
fn every_setting_has_a_place_in_the_report() {
    for setting in SETTINGS {
        assert!(
            SETTINGS.iter().filter(|other| **other == setting).count() == 1,
            "{} appears more than once in SETTINGS",
            setting.name()
        );
    }

    assert!(
        SETTINGS.windows(2).all(|pair| pair[0] < pair[1]),
        "SETTINGS is not in the order bay config show reports"
    );
}

#[test]
fn archive_retention_days_defaults_to_thirty_days() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert_eq!(resolved.config.archive_retention_days(), 30);
    assert!(!resolved.config.is_set(Setting::ArchiveRetentionDays));
    assert!(
        resolved
            .describe()
            .contains("\narchive_retention_days (default): 30\n"),
        "{}",
        resolved.describe()
    );
}

#[test]
fn a_configured_archive_retention_is_reported_by_both_forms() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "archive_retention_days = 14\n");

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(resolved.config.archive_retention_days(), 14);
    assert!(resolved.config.is_set(Setting::ArchiveRetentionDays));
    assert!(
        resolved
            .describe()
            .contains("\narchive_retention_days (set): 14\n"),
        "{}",
        resolved.describe()
    );
    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
    assert_eq!(value["set"], serde_json::json!(["archive_retention_days"]));
    assert_eq!(
        value["config"]["archive_retention_days"],
        serde_json::json!(14)
    );
}

#[test]
fn a_zero_archive_retention_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "archive_retention_days = 0\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(
        error,
        Error::SettingDaysNotPositive {
            setting: ARCHIVE_RETENTION_DAYS_SETTING
        }
    ));
    assert_eq!(
        error.to_string(),
        "archive_retention_days must be a positive number of days"
    );
}

#[test]
fn a_negative_archive_retention_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "archive_retention_days = -1\n");

    let error = load_from(path, home()).expect_err("fails");

    assert!(matches!(error, Error::ParseConfig { .. }));
}

#[test]
fn an_emptied_library_is_reported_as_set() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(&path, "project_library = []\n");

    let resolved = load_from(path.clone(), home()).expect("loads");

    assert!(resolved.config.is_set(Setting::ProjectLibrary));
    assert!(
        resolved
            .describe()
            .contains("\nproject_library (set): (none)\n")
    );
}

#[test]
fn library_update_settings_default_to_five_threads_and_four_failures() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(resolved.config.library_update_threads(), 5);
    assert!(!resolved.config.is_set(Setting::LibraryUpdateThreads));
    assert_eq!(resolved.config.library_update_failure_threshold(), 4);
    assert!(
        !resolved
            .config
            .is_set(Setting::LibraryUpdateFailureThreshold)
    );
}

#[test]
fn configured_library_update_settings_are_reported_by_both_forms() {
    let directory = TempDir::new().expect("temp dir");
    let path = path_in(directory.path());
    write_config(
        &path,
        "library_update_threads = 2\nlibrary_update_failure_threshold = 3\n",
    );

    let resolved = load_from(path, home()).expect("loads");

    assert_eq!(resolved.config.library_update_threads(), 2);
    assert_eq!(resolved.config.library_update_failure_threshold(), 3);
    assert!(resolved.config.is_set(Setting::LibraryUpdateThreads));
    assert!(
        resolved
            .config
            .is_set(Setting::LibraryUpdateFailureThreshold)
    );
    let described = resolved.describe();
    assert!(
        described.contains("\nlibrary_update_threads (set): 2\n"),
        "{described}"
    );
    assert!(
        described.contains("\nlibrary_update_failure_threshold (set): 3\n"),
        "{described}"
    );
    let value: serde_json::Value =
        serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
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
fn zero_library_update_counts_are_rejected_naming_the_setting() {
    for (setting, name) in [
        ("library_update_threads", LIBRARY_UPDATE_THREADS_SETTING),
        (
            "library_update_failure_threshold",
            LIBRARY_UPDATE_FAILURE_THRESHOLD_SETTING,
        ),
    ] {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, &format!("{setting} = 0\n"));

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingNotPositive { setting: reported } if reported == name
        ));
        assert_eq!(
            error.to_string(),
            format!("{name} must be a positive integer")
        );
    }
}

#[test]
fn negative_or_non_integer_library_update_counts_are_rejected_by_toml() {
    for text in [
        "library_update_threads = -1\n",
        "library_update_threads = \"two\"\n",
        "library_update_threads = 1.5\n",
        "library_update_failure_threshold = -1\n",
        "library_update_failure_threshold = \"four\"\n",
        "library_update_failure_threshold = 1.5\n",
    ] {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, text);

        let error = load_from(path, home()).expect_err("fails");

        assert!(
            matches!(error, Error::ParseConfig { .. }),
            "{text:?} did not fail TOML parsing: {error}"
        );
    }
}

mod config_update;
