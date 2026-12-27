use std::fs;

use tempfile::TempDir;

use super::super::update as config_update;
use super::super::{SETTINGS, Setting, template};

#[test]
fn every_setting_has_one_documented_section() {
    let documented: Vec<Setting> = template::documented_settings().collect();

    for setting in SETTINGS {
        assert_eq!(
            documented.iter().filter(|other| **other == setting).count(),
            1,
            "{} does not appear exactly once in the template sections",
            setting.name()
        );
    }
    assert_eq!(
        documented.len(),
        SETTINGS.len(),
        "the template lists a setting that is not in SETTINGS"
    );
}

#[test]
fn the_project_library_section_is_last() {
    assert_eq!(
        template::documented_settings().last(),
        Some(Setting::ProjectLibrary)
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_at_a_candidate_temporary_path_is_not_followed() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let target = directory.path().join("config.toml");
    let victim = directory.path().join("victim");
    fs::write(&victim, "untouched\n").expect("writes the victim file");
    let candidate = config_update::temp_path(&target, 0);
    symlink(&victim, &candidate).expect("creates the candidate symlink");

    let (temp, file) = config_update::create_temp(&target).expect("creates a temporary file");
    drop(file);

    assert_ne!(temp, candidate, "the symlinked candidate was used");
    assert_eq!(
        fs::read_to_string(&victim).expect("reads the victim"),
        "untouched\n"
    );
    assert!(
        fs::symlink_metadata(&candidate)
            .expect("reads the candidate")
            .file_type()
            .is_symlink(),
        "the candidate symlink was replaced"
    );
    let _ = fs::remove_file(&temp);
}
