use super::skills::{skill_path, write_skill};
use super::*;
use tempfile::TempDir;

/// The largest guide `bay skills get` may print, in bytes.
///
/// The cap is sized so the guide fits inside the tightest default
/// command-output window of the harnesses this project supports, which is
/// what keeps the whole guide visible to an agent that runs the command.
/// The number and the sources for it are in
/// docs/research/agent-skill-distribution.md.
const GUIDE_SIZE_CAP: usize = 20 * 1024;

fn workbay() -> &'static Skill {
    Skill::find("workbay").expect("the workbay skill is bundled")
}

fn home(directory: &TempDir) -> Option<OsString> {
    Some(directory.path().as_os_str().to_owned())
}

fn skill_path_in(root: &Path) -> PathBuf {
    skill_path(root, workbay())
}

fn write_installed(root: &Path, content: &str) {
    let path = skill_path_in(root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the directory");
    fs::write(path, content).expect("writes the skill");
}

/// Writes bytes that are not valid UTF-8 at the bundled skill's path.
fn write_bytes(root: &Path, content: &[u8]) {
    let path = skill_path_in(root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the directory");
    fs::write(path, content).expect("writes the skill");
}

/// The bundled stub with its revision replaced.
fn with_revision(revision: &str) -> String {
    workbay().stub().replace(
        &format!("version: \"{}\"", workbay().revision()),
        &format!("version: \"{revision}\""),
    )
}

#[test]
fn instructions_point_at_the_bundled_skills() {
    let text = instructions();

    assert!(text.contains("bay skills get working-in-a-bay"));
    assert!(text.contains("bay skills get workbay"));
    assert!(text.contains("bay skills get workbay-admin"));
    assert!(text.contains("bay add"));
    assert!(text.contains("bay close"));
    assert!(text.contains("workbay.json"));
    assert!(text.contains("the bay has been archived"));
}

#[test]
fn instructions_point_only_at_bundled_skills() {
    let text = instructions();
    let prefix = "bay skills get ";
    let mut names = Vec::new();
    for (index, _) in text.match_indices(prefix) {
        let rest = &text[index + prefix.len()..];
        let end = rest
            .find(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
            .unwrap_or(rest.len());
        names.push(&rest[..end]);
    }

    assert!(names.contains(&"working-in-a-bay"), "{names:?}");
    assert!(names.contains(&"workbay"), "{names:?}");
    for name in names {
        assert!(Skill::find(name).is_some(), "{name} is not bundled");
    }
}

#[test]
fn each_stub_points_at_its_own_guide() {
    for skill in Skill::stubbed() {
        let stub = skill.stub();
        assert!(
            stub.contains(&format!("`bay skills get {}`", skill.name)),
            "the {} stub does not name its own guide: {stub}",
            skill.name,
        );
    }
}

#[test]
fn stubbed_skills_have_matching_frontmatter() {
    for skill in Skill::stubbed() {
        let frontmatter = skill.frontmatter();

        assert_eq!(frontmatter.name.as_ref(), skill.name);
        assert!(!frontmatter.description.trim().is_empty());
        assert!(
            frontmatter
                .version
                .as_deref()
                .and_then(parse_revision)
                .is_some(),
            "{} records no integer revision",
            skill.name
        );
    }
}

#[test]
fn guides_without_a_stub_are_bundled_with_a_description() {
    let admin = Skill::find("workbay-admin").expect("the workbay-admin guide is bundled");

    assert!(!Skill::stubbed().any(|skill| skill.name == admin.name));
    assert!(!admin.description().trim().is_empty());
    assert!(!admin.guide.starts_with("---"));
}

#[test]
fn workbay_guide_indexes_the_admin_guide() {
    let guide = workbay().guide;

    for command in ["bay config init", "bay shell init <shell>", "bay cd <slug>"] {
        assert!(guide.contains(command), "the guide does not name {command}");
    }
    assert!(guide.contains("bay skills get <name>"));
    assert!(guide.contains("bay skills get workbay-admin"));
}

#[test]
fn guides_stay_within_the_output_window() {
    for skill in Skill::all() {
        assert!(
            skill.guide.len() <= GUIDE_SIZE_CAP,
            "the {} guide is {} bytes, over the {GUIDE_SIZE_CAP}-byte cap",
            skill.name,
            skill.guide.len()
        );
    }
}

#[test]
fn frontmatter_reads_quoted_values() {
    let frontmatter = Frontmatter::parse(
        "---\nname: \"demo\"\ndescription: \"A demo: with a colon\"\nmetadata:\n  version: \"2\"\n---\nbody\n",
    )
    .expect("parses");

    assert_eq!(frontmatter.name.as_ref(), "demo");
    assert_eq!(frontmatter.description.as_ref(), "A demo: with a colon");
    assert_eq!(
        frontmatter.version.as_deref().and_then(parse_revision),
        Some(2)
    );
}

#[test]
fn frontmatter_reads_crlf_and_comments() {
    let frontmatter = Frontmatter::parse(
        "---\r\nname: \"demo\"\r\ndescription: \"A demo\"\r\n# a comment\r\nmetadata:\r\n  version: \"3\"\r\n---\r\nbody\r\n",
    )
    .expect("parses");

    assert_eq!(frontmatter.name.as_ref(), "demo");
    assert_eq!(frontmatter.description.as_ref(), "A demo");
    assert_eq!(
        frontmatter.version.as_deref().and_then(parse_revision),
        Some(3)
    );
}

#[test]
fn frontmatter_requires_a_name_and_description() {
    assert!(Frontmatter::parse("no frontmatter").is_none());
    assert!(Frontmatter::parse("---\nname: \"demo\"\n---\n").is_none());
    assert!(Frontmatter::parse("---\ndescription: \"demo\"\n---\n").is_none());
}

#[test]
fn status_reports_a_missing_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");

    let reported = status(&root);

    assert!(matches!(reported[0].state, State::Missing { .. }));
    assert_eq!(reported[0].state.revision(), None);
}

#[test]
fn status_reports_a_current_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, workbay().stub());

    let reported = status(&root);

    assert!(matches!(
        reported[0].state,
        State::Current { revision, .. } if revision == workbay().revision()
    ));
}

#[test]
fn status_reports_an_older_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("0"));

    let reported = status(&root);

    assert!(matches!(
        reported[0].state,
        State::Older { revision: 0, .. }
    ));
}

#[test]
fn status_reports_a_newer_stub() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("9"));

    let reported = status(&root);

    assert!(matches!(
        reported[0].state,
        State::Newer { revision: 9, .. }
    ));
}

#[test]
fn status_reports_a_file_without_frontmatter() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason == "the file has no readable frontmatter"
    ));
}

#[test]
fn status_reports_a_foreign_name() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(
        &root,
        "---\nname: \"other\"\ndescription: \"Another skill\"\nmetadata:\n  version: \"1\"\n---\n",
    );

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: Some(1), reason, .. }
            if reason.contains("not \"workbay\"")
    ));
}

#[test]
fn status_reports_a_stub_without_a_revision() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(
        &root,
        "---\nname: \"workbay\"\ndescription: \"A workbay skill\"\n---\n",
    );

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason == "the file records no revision"
    ));
}

#[test]
fn status_reports_a_non_integer_revision() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, &with_revision("one"));

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason.contains("not an integer")
    ));
}

#[test]
fn status_reports_different_text_at_the_bundled_revision() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let content = format!("{}\nCustom note\n", workbay().stub());
    write_installed(&root, &content);

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision, reason, .. }
            if *revision == Some(workbay().revision())
                && reason.contains("differs from the stub")
    ));
}

#[test]
fn status_reports_a_directory_at_the_skill_path() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    fs::create_dir_all(skill_path_in(&root)).expect("creates a directory");

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason.starts_with("the file could not be read:")
    ));
}

#[test]
fn status_reports_a_file_that_is_not_utf8() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_bytes(&root, &[0xff, 0xfe, 0x00]);

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason.starts_with("the file could not be read:")
    ));
}

#[cfg(unix)]
#[test]
fn status_reports_a_dangling_symlink() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let path = skill_path_in(&root);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(directory.path().join("missing/SKILL.md"), &path).expect("creates the symlink");

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason.contains("target is missing")
    ));
}

#[cfg(unix)]
#[test]
fn status_reports_a_dangling_skill_directory_link() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(directory.path().join("missing"), &skill_directory)
        .expect("creates the directory link");

    let reported = status(&root);

    assert!(matches!(
        &reported[0].state,
        State::Unexpected { revision: None, reason, .. }
            if reason.contains("skill directory is a symbolic link whose target is missing")
    ));
}

#[cfg(unix)]
#[test]
fn status_reports_a_directory_link_without_a_stub_as_missing() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    let dotfiles = directory.path().join("dotfiles").join(workbay().name);
    fs::create_dir_all(&dotfiles).expect("creates the target directory");
    let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(&dotfiles, &skill_directory).expect("creates the directory link");

    let reported = status(&root);

    assert!(matches!(reported[0].state, State::Missing { .. }));
}

#[test]
fn status_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, workbay().stub());

    let reported = status(&root);
    let json = Inspection::to_json(&reported).expect("renders JSON");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");

    assert_eq!(
        value[0]["path"],
        serde_json::json!(skill_path_in(&root).to_string_lossy())
    );
    assert_eq!(value[0]["state"], serde_json::json!("current"));
    assert_eq!(
        value[0]["installed_revision"],
        serde_json::json!(workbay().revision())
    );
    assert_eq!(
        value[0]["bundled_revision"],
        serde_json::json!(workbay().revision())
    );
    assert!(value[0]["reason"].is_null(), "{value}");
    assert_eq!(value[1]["state"], serde_json::json!("not_installed"));
    assert!(value[1]["installed_revision"].is_null(), "{value}");
    assert!(value[1]["reason"].is_null(), "{value}");
}

#[test]
fn status_json_explains_an_unexpected_file() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");
    write_installed(&root, "different");

    let reported = status(&root);
    let json = Inspection::to_json(&reported).expect("renders JSON");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");

    assert_eq!(value[0]["state"], serde_json::json!("unexpected"));
    assert_eq!(
        value[0]["reason"],
        serde_json::json!("the file has no readable frontmatter")
    );
}

#[test]
fn inspection_describes_every_state() {
    let directory = TempDir::new().expect("temp dir");
    let root = directory.path().join("store");

    let missing = status(&root);
    assert_eq!(
        missing[0].describe(&root, home(&directory)),
        "workbay\n  not installed under ~/store"
    );

    write_installed(&root, workbay().stub());
    let current = status(&root);
    assert_eq!(
        current[0].describe(&root, home(&directory)),
        "workbay\n  current at ~/store/skills/workbay/SKILL.md, revision 2"
    );

    write_installed(&root, &with_revision("0"));
    let older = status(&root);
    assert_eq!(
        older[0].describe(&root, home(&directory)),
        "workbay\n  older at ~/store/skills/workbay/SKILL.md, revision 0 installed, revision 2 bundled"
    );

    write_installed(&root, &with_revision("9"));
    let newer = status(&root);
    assert_eq!(
        newer[0].describe(&root, home(&directory)),
        "workbay\n  newer at ~/store/skills/workbay/SKILL.md, revision 9 installed, revision 2 bundled"
    );

    write_installed(&root, "different");
    let unexpected = status(&root);
    assert_eq!(
        unexpected[0].describe(&root, home(&directory)),
        "workbay\n  unexpected at ~/store/skills/workbay/SKILL.md: the file has no readable frontmatter"
    );
}

mod store;
