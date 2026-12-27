use super::*;

#[test]
fn install_writes_every_bundled_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");

    let installed = install_all(&root, false).expect("installs");
    let skills: Vec<&Skill> = Skill::stubbed().collect();

    assert_eq!(installed.len(), skills.len());
    for (item, skill) in installed.iter().zip(skills) {
        assert!(item.changed);
        assert_eq!(item.revision, skill.revision());
        assert_eq!(
            fs::read_to_string(skill_path(&root, skill)).expect("reads the skill"),
            skill.stub()
        );
    }
}

#[test]
fn install_reports_an_identical_stub_as_unchanged() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    install_all(&root, false).expect("installs");

    let installed = install_all(&root, false).expect("installs again");

    assert!(installed.iter().all(|item| !item.changed));
}

#[test]
fn install_refuses_an_unexpected_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let error = install_all(&root, false).expect_err("refuses");

    assert!(matches!(error, Error::SkillUnexpected { .. }));
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        "different"
    );
}

#[test]
fn install_refuses_an_older_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let content = with_revision("0");
    write_installed(&root, &content);

    let error = install_all(&root, false).expect_err("refuses");

    assert!(matches!(
        error,
        Error::SkillOlder {
            installed: 0,
            bundled,
            ..
        } if bundled == workbay().revision()
    ));
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        content
    );
}

#[test]
fn install_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("9"));

    let error = install_all(&root, false).expect_err("refuses");

    assert!(matches!(
        error,
        Error::SkillDowngrade {
            installed: 9,
            bundled,
            ..
        } if bundled == workbay().revision()
    ));
}

#[test]
fn install_replaces_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("9"));

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn install_replaces_a_file_that_is_not_utf8_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_bytes(&root, &[0xff, 0xfe, 0x00]);

    let error = install_all(&root, false).expect_err("refuses");
    assert!(matches!(error, Error::SkillUnexpected { .. }));

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn install_replaces_a_different_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("0"));

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn update_refreshes_an_older_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("0"));

    let updated = update_all(&root, false).expect("updates");

    assert!(updated[0].installed);
    assert!(updated[0].changed);
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn update_reports_a_current_stub_as_unchanged() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    install_all(&root, false).expect("installs");

    let updated = update_all(&root, false).expect("updates");

    assert!(updated.iter().all(|item| item.installed));
    assert!(updated.iter().all(|item| !item.changed));
}

#[test]
fn update_reports_a_missing_skill_as_not_installed() {
    let directory = TempDir::new().expect("temp dir");

    let updated = update_all(directory.path(), false).expect("updates");

    assert!(updated.iter().all(|item| !item.installed));
    assert!(updated.iter().all(|item| !item.changed));
}

#[test]
fn update_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let content = with_revision("9");
    write_installed(&root, &content);

    let error = update_all(&root, false).expect_err("refuses");

    assert!(matches!(
        error,
        Error::SkillDowngrade {
            installed: 9,
            bundled,
            ..
        } if bundled == workbay().revision()
    ));
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        content
    );
}

#[test]
fn update_replaces_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("9"));

    let updated = update_all(&root, true).expect("updates");

    assert!(updated[0].installed);
    assert!(updated[0].changed);
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn update_refuses_an_unexpected_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let error = update_all(&root, false).expect_err("refuses");

    assert!(matches!(error, Error::SkillUnexpected { .. }));
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        "different"
    );
}

#[test]
fn update_replaces_an_unexpected_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let updated = update_all(&root, true).expect("updates");

    assert!(updated[0].changed);
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn update_refuses_a_file_that_is_not_utf8() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_bytes(&root, &[0xff, 0xfe, 0x00]);

    let error = update_all(&root, false).expect_err("fails");

    assert!(matches!(error, Error::SkillUnexpected { .. }));
}

#[test]
fn remove_deletes_an_installed_stub_and_its_empty_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, workbay().stub());

    let removed = remove_all(&root, false).expect("removes");

    assert!(removed[0].removed);
    assert!(!skill_path_in(&root).exists());
    assert!(!root.join(SKILLS_DIRECTORY).join(workbay().name).exists());
    assert!(
        root.join(SKILLS_DIRECTORY).is_dir(),
        "the skills directory was removed"
    );
}

#[test]
fn remove_leaves_a_directory_that_holds_something_else() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, workbay().stub());
    let notes = root
        .join(SKILLS_DIRECTORY)
        .join(workbay().name)
        .join("notes.md");
    fs::write(&notes, "notes").expect("writes a file beside the stub");

    remove_all(&root, false).expect("removes");

    assert!(notes.is_file());
    assert!(!skill_path_in(&root).exists());
}

#[test]
fn remove_deletes_an_older_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("0"));

    let removed = remove_all(&root, false).expect("removes");

    assert!(removed[0].removed);
    assert_eq!(removed[0].revision, Some(0));
    assert!(!skill_path_in(&root).exists());
}

#[test]
fn remove_reports_a_missing_stub_as_not_installed() {
    let directory = TempDir::new().expect("temp dir");

    let removed = remove_all(directory.path(), false).expect("removes");

    assert!(removed.iter().all(|item| !item.removed));
    assert!(removed.iter().all(|item| item.revision.is_none()));
}

#[test]
fn remove_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("9"));

    let error = remove_all(&root, false).expect_err("refuses");

    assert!(matches!(
        error,
        Error::SkillNewerNotRemoved {
            installed: 9,
            bundled,
            ..
        } if bundled == workbay().revision()
    ));
    assert!(skill_path_in(&root).is_file());
}

#[test]
fn remove_deletes_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("9"));

    let removed = remove_all(&root, true).expect("removes");

    assert!(removed[0].removed);
    assert!(!skill_path_in(&root).exists());
}

#[test]
fn remove_refuses_an_unexpected_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let error = remove_all(&root, false).expect_err("refuses");

    assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));
    assert!(skill_path_in(&root).is_file());
}

#[test]
fn remove_deletes_an_unexpected_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let removed = remove_all(&root, true).expect("removes");

    assert!(removed[0].removed);
    assert_eq!(removed[0].revision, None);
    assert!(!skill_path_in(&root).exists());
}

#[test]
fn remove_refuses_a_file_that_is_not_utf8() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_bytes(&root, &[0xff, 0xfe, 0x00]);

    let error = remove_all(&root, false).expect_err("fails");

    assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));
}

#[cfg(unix)]
#[test]
fn remove_unlinks_a_dangling_symlink() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let path = skill_path_in(&root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(directory.path().join("missing/SKILL.md"), &path).expect("creates the symlink");

    let removed = remove_all(&root, true).expect("removes");

    assert!(removed[0].removed);
    assert!(
        fs::symlink_metadata(&path).is_err(),
        "the dangling link is still there"
    );
    assert!(!root.join(SKILLS_DIRECTORY).join(workbay().name).exists());
}

#[cfg(unix)]
#[test]
fn remove_unlinks_a_dangling_skill_directory_link() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(directory.path().join("missing"), &skill_directory)
        .expect("creates the directory link");

    let error = remove_all(&root, false).expect_err("refuses");
    assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));

    let removed = remove_all(&root, true).expect("removes");

    assert!(removed[0].removed);
    assert_eq!(removed[0].path, skill_directory);
    assert!(
        fs::symlink_metadata(&skill_directory).is_err(),
        "the dangling directory link is still there"
    );
    assert!(root.join(SKILLS_DIRECTORY).is_dir());
}

#[test]
fn remove_deletes_a_file_at_the_skill_directory_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    fs::write(&skill_directory, "not a directory").expect("writes a file at the directory path");

    let error = remove_all(&root, false).expect_err("refuses");
    assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));

    let removed = remove_all(&root, true).expect("removes");

    assert!(removed[0].removed);
    assert_eq!(removed[0].path, skill_directory);
    assert!(!skill_directory.exists());
    assert!(root.join(SKILLS_DIRECTORY).is_dir());
}

#[cfg(unix)]
#[test]
fn install_replaces_a_dangling_symlink() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let target = directory.path().join("dotfiles").join(SKILL_FILE_NAME);
    fs::create_dir_all(target.parent().expect("has a parent"))
        .expect("creates the target directory");
    let path = skill_path_in(&root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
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

#[cfg(unix)]
#[test]
fn remove_unlinks_a_symlinked_skill_directory_and_keeps_its_target() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let dotfiles = directory.path().join("dotfiles").join(workbay().name);
    fs::create_dir_all(&dotfiles).expect("creates the target directory");
    fs::write(dotfiles.join(SKILL_FILE_NAME), workbay().stub()).expect("writes the target");

    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(&dotfiles, &skill_directory).expect("creates the directory link");

    let removed = remove_all(&root, false).expect("removes");

    assert!(removed[0].removed);
    assert_eq!(removed[0].path, skill_directory);
    assert!(
        fs::symlink_metadata(&skill_directory).is_err(),
        "the store's directory link is still there"
    );
    assert_eq!(
        fs::read_to_string(dotfiles.join(SKILL_FILE_NAME)).expect("reads the target"),
        workbay().stub()
    );
}

#[cfg(unix)]
#[test]
fn install_replaces_a_dangling_skill_directory_link_with_force() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(directory.path().join("missing"), &skill_directory)
        .expect("creates the directory link");

    let error = install_all(&root, false).expect_err("refuses");
    assert!(matches!(error, Error::SkillUnexpected { .. }));
    assert!(
        fs::symlink_metadata(&skill_directory)
            .expect("reads the link")
            .file_type()
            .is_symlink(),
        "a refused install changed the link"
    );

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
    let metadata = fs::symlink_metadata(&skill_directory).expect("reads the directory");
    assert!(metadata.is_dir());
    assert!(!metadata.file_type().is_symlink());
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn install_replaces_a_file_at_the_skill_directory_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    fs::write(&skill_directory, "not a directory").expect("writes a file at the directory path");

    let error = install_all(&root, false).expect_err("refuses");
    assert!(matches!(error, Error::SkillUnexpected { .. }));
    assert!(skill_directory.is_file());

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
    assert!(skill_directory.is_dir());
    assert_eq!(
        fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn write_skill_reports_a_directory_that_cannot_be_created() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let skills_directory = root.join(SKILLS_DIRECTORY);
    fs::create_dir_all(&root).expect("creates the store");
    fs::write(&skills_directory, "not a directory").expect("writes a file at the skills path");

    let path = skills_directory.join(workbay().name).join(SKILL_FILE_NAME);
    let error = write_skill(&path, workbay()).expect_err("fails");

    assert!(matches!(error, Error::WriteSkill { .. }));
}

#[test]
fn write_skill_removes_a_temporary_file_when_replacing_fails() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let path = skill_path_in(&root);
    fs::create_dir_all(&path).expect("creates a directory at the skill path");
    fs::write(path.join("notes.md"), "notes").expect("writes a file beside the path");

    let error = write_skill(&path, workbay()).expect_err("fails");

    assert!(matches!(error, Error::WriteSkill { .. }));
    assert!(!path.with_file_name(SKILL_TEMP_FILE_NAME).exists());
    assert!(path.join("notes.md").is_file());
}

#[test]
fn install_leaves_no_temporary_file() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");

    install_all(&root, false).expect("installs");

    assert!(
        !skill_path_in(&root)
            .with_file_name(SKILL_TEMP_FILE_NAME)
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn install_writes_through_a_symlinked_skill_file() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let target = directory.path().join("dotfiles").join(SKILL_FILE_NAME);
    fs::create_dir_all(target.parent().expect("has a parent"))
        .expect("creates the target directory");
    fs::write(&target, "different").expect("writes the target");

    let path = skill_path_in(&root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let installed = install_all(&root, true).expect("installs");

    assert!(installed[0].changed);
    assert_eq!(
        fs::read_to_string(&target).expect("reads the target"),
        workbay().stub()
    );
    assert!(
        fs::symlink_metadata(&path)
            .expect("reads the link")
            .file_type()
            .is_symlink()
    );
}

#[cfg(unix)]
#[test]
fn remove_unlinks_a_symlinked_skill_file_and_keeps_its_target() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let target = directory.path().join("dotfiles").join(SKILL_FILE_NAME);
    fs::create_dir_all(target.parent().expect("has a parent"))
        .expect("creates the target directory");
    fs::write(&target, workbay().stub()).expect("writes the target");

    let path = skill_path_in(&root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let removed = remove_all(&root, false).expect("removes");

    assert!(removed[0].removed);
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
fn stale_skill_warnings_are_quiet_without_an_installed_skill() {
    let directory = TempDir::new().expect("temp dir");

    assert!(stale_skill_warnings(home(&directory)).is_empty());
}

#[test]
fn stale_skill_warnings_report_every_installed_stub() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join(".agents");
    let skills: Vec<&Skill> = Skill::stubbed().collect();
    for skill in &skills {
        let path = skill_path(&store, skill);
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("creates the skill directory");
        let content = skill.stub().replace(
            &format!("version: \"{}\"", skill.revision()),
            "version: \"0\"",
        );
        fs::write(path, content).expect("writes the skill");
    }

    let warnings = stale_skill_warnings(home(&directory));

    assert_eq!(warnings.len(), skills.len());
    for (warning, skill) in warnings.iter().zip(skills) {
        assert!(warning.contains(skill.name), "{warning}");
        assert!(warning.contains("revision 0"), "{warning}");
    }
}

#[test]
fn stale_skill_warning_reports_an_older_revision() {
    let directory = TempDir::new().expect("temp dir");
    write_installed(&directory.path().join(".agents"), &with_revision("0"));

    let warnings = stale_skill_warnings(home(&directory));
    let warning = warnings.first().expect("warns");

    assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
    assert!(warning.contains("revision 0"), "{warning}");
    assert!(
        warning.contains(&format!("revision {}", workbay().revision())),
        "{warning}"
    );
    assert!(warning.contains(env!("CARGO_PKG_VERSION")), "{warning}");
    assert!(warning.contains("older"), "{warning}");
    assert!(warning.contains("bay skills update"), "{warning}");
}

#[test]
fn stale_skill_warning_reports_a_newer_revision() {
    let directory = TempDir::new().expect("temp dir");
    write_installed(&directory.path().join(".agents"), &with_revision("9"));

    let warnings = stale_skill_warnings(home(&directory));
    let warning = warnings.first().expect("warns");

    assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
    assert!(warning.contains("revision 9"), "{warning}");
    assert!(warning.contains("newer"), "{warning}");
    assert!(warning.contains("newer version of bay"), "{warning}");
    assert!(warning.contains("bay skills update --force"), "{warning}");
}

#[test]
fn stale_skill_warning_reports_a_file_that_is_not_utf8() {
    let directory = TempDir::new().expect("temp dir");
    write_bytes(&directory.path().join(".agents"), &[0xff, 0xfe, 0x00]);

    let warnings = stale_skill_warnings(home(&directory));
    let warning = warnings.first().expect("warns");

    assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
    assert!(warning.contains("could not be read"), "{warning}");
    assert!(warning.contains("bay skills install --force"), "{warning}");
}

#[test]
fn stale_skill_warning_reports_every_unrecognised_stub() {
    let cases = [
        ("different".to_owned(), "no readable frontmatter"),
        (
            "---\nname: \"other\"\ndescription: \"Another skill\"\nmetadata:\n  version: \"1\"\n---\n"
                .to_owned(),
            "names the skill",
        ),
        (
            "---\nname: \"workbay\"\ndescription: \"A workbay skill\"\n---\n".to_owned(),
            "records no revision",
        ),
        (with_revision("one"), "not an integer"),
        (
            format!("{}\nCustom note\n", workbay().stub()),
            "differs from the stub",
        ),
    ];

    for (content, expected) in cases {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), &content);

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("unrecognised"), "{warning}");
        assert!(warning.contains(expected), "{warning}");
        assert!(warning.contains("bay skills install --force"), "{warning}");
    }
}

#[test]
fn stale_skill_warning_is_quiet_for_the_current_stub() {
    let directory = TempDir::new().expect("temp dir");
    write_installed(&directory.path().join(".agents"), workbay().stub());

    assert!(stale_skill_warnings(home(&directory)).is_empty());
}

#[test]
fn skill_root_expands_a_tilde() {
    let temp = TempDir::new().expect("temp dir");
    let home = Some(temp.path().as_os_str().to_owned());

    for directory in [None, Some(PathBuf::from("~/.agents"))] {
        let root = skill_root(directory, home.clone()).expect("resolves");
        assert_eq!(root, temp.path().join(".agents"));
    }
}

#[test]
fn skill_root_rejects_a_relative_directory() {
    let error = skill_root(Some(PathBuf::from("store")), None).expect_err("rejects");

    assert!(matches!(
        error,
        Error::SettingPathNotAbsolute {
            setting: "--dir",
            ..
        }
    ));
}

#[test]
fn skill_root_requires_home_for_the_default() {
    let error = skill_root(None, None).expect_err("rejects");

    assert!(matches!(
        error,
        Error::NoHomeForSetting {
            setting: "the skill store"
        }
    ));
}
