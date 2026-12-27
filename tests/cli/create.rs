use std::fs;

use tempfile::TempDir;
use workbay::agent;

use crate::support::*;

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

/// Asserts a generated slug has the three-word shape `bay create` produces.
fn assert_generated_slug(slug: &str) {
    let words: Vec<&str> = slug.split('-').collect();

    assert_eq!(words.len(), 3, "expected three words in {slug:?}");
    for word in &words {
        assert!(
            (3..=7).contains(&word.len()),
            "word outside 3 to 7 letters in {slug:?}: {word:?}"
        );
        assert!(
            word.bytes().all(|byte| byte.is_ascii_lowercase()),
            "word outside lowercase ASCII letters in {slug:?}: {word:?}"
        );
    }

    let mut distinct = words.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), words.len(), "repeated word in {slug:?}");
    assert!(
        slug.len() <= 23,
        "generated slug exceeds three 7-letter words and two dashes: {slug:?}"
    );
}

/// Checks the success line for a generated bay and returns its generated slug.
fn created_generated_slug(stdout: &str) -> &str {
    let rest = stdout
        .strip_prefix("✓ Created bay ")
        .unwrap_or_else(|| panic!("unexpected stdout: {stdout}"));
    let (slug, location) = rest
        .split_once(" at ~/workbays/")
        .unwrap_or_else(|| panic!("unexpected stdout: {stdout}"));

    assert_eq!(location, format!("{slug}\n"));
    assert_generated_slug(slug);
    slug
}

#[test]
fn create_generates_a_slug_when_none_is_given() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["create"]));
    let slug = created_generated_slug(&stdout);
    let bay = workbays_root(directory.path()).join(slug);

    assert!(bay.is_dir(), "the generated bay directory was not created");
    assert!(bay.join("workbay.json").is_file());
    assert_eq!(
        fs::read_to_string(bay.join(agent::INSTRUCTIONS_FILE_NAME))
            .expect("reads the instructions"),
        agent::instructions()
    );
}

#[test]
fn create_prints_a_generated_slug_as_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["create", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    let slug = value["slug"].as_str().expect("slug is a string");

    assert_generated_slug(slug);
    let bay = workbays_root(directory.path()).join(slug);
    assert_eq!(value["path"], serde_json::json!(bay));
    assert_eq!(value["version"], serde_json::json!(1));
    assert!(value["created_at"].is_string());
    assert!(bay.join(agent::INSTRUCTIONS_FILE_NAME).is_file());
    assert_eq!(
        value.as_object().expect("an object").len(),
        4,
        "unexpected fields: {value}"
    );
}

#[test]
fn create_with_cd_moves_the_shell_into_the_new_bay() {
    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["create", "fix-retry", "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        directive_target(&directive),
        workbays_root(directory.path()).join("fix-retry")
    );
}

#[test]
fn create_with_cd_and_no_slug_moves_the_shell_into_the_generated_bay() {
    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["create", "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    let slug = created_generated_slug(&stdout);
    assert_eq!(
        directive_target(&directive),
        workbays_root(directory.path()).join(slug)
    );
}

#[test]
fn create_moves_the_shell_when_the_configuration_asks_for_it() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["create", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        directive_target(&directive),
        workbays_root(directory.path()).join("fix-retry")
    );
}

#[test]
fn create_with_no_cd_leaves_the_shell_where_the_configuration_would_move_it() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["create", "fix-retry", "--no-cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a run that declined the move asked the shell to change directory"
    );
}

#[test]
fn create_leaves_the_shell_where_it_is_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["create", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "an unconfigured create asked the shell to change directory"
    );
}

#[test]
fn create_warns_that_the_shell_did_not_move_and_which_bay_it_created() {
    let directory = TempDir::new().expect("temp dir");

    // No directive file is in the environment, which is what a run without the
    // shell integration gets. The bay is still created, so the command succeeds
    // and the warning has to name the bay for a reader who sees only stderr.
    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["create", "fix-retry", "--cd"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "{CREATE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
    assert!(
        workbays_root(directory.path())
            .join("fix-retry")
            .join("workbay.json")
            .is_file(),
        "the bay was not created"
    );
}

#[test]
fn create_warns_when_the_configuration_asked_for_a_move_it_could_not_make() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_create = true\n");

    // The warning is about a move that could not happen, not about who asked for
    // it, so a configured move reports exactly what an explicit one does.
    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "{CREATE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
}

#[test]
fn create_reports_a_directive_variable_that_names_no_usable_file() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("missing");

    // The wrapper creates the file before it runs the command, so a variable that
    // names nothing means no shell is listening for this run, whatever set it.
    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &missing)
            .args(["create", "fix-retry", "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "{CREATE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
    assert!(!missing.exists(), "create created the directive file");
}

#[cfg(unix)]
#[test]
fn create_warns_when_it_cannot_write_the_directive() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());
    fs::set_permissions(&directive, fs::Permissions::from_mode(0o444))
        .expect("makes the file read-only");

    // A process that bypasses the permission, which includes root, would see the
    // write succeed, so the test would fail for a reason unrelated to bay.
    if fs::OpenOptions::new().write(true).open(&directive).is_ok() {
        eprintln!("skipping: this process can write a read-only file");
        return;
    }

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["create", "fix-retry", "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert!(
        stderr.starts_with(&format!(
            "{CREATE_NOT_MOVED_WARNING}writing the shell directive "
        )),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains(&directive.display().to_string()),
        "the warning did not name the directive file: {stderr}"
    );
}

#[test]
fn create_with_cd_leaves_the_json_record_unchanged() {
    let directory = TempDir::new().expect("temp dir");
    let bay = workbays_root(directory.path()).join("fix-retry");

    let plain = success(&run_in(
        directory.path(),
        &["create", "fix-retry", "--json"],
    ));

    // The same bay is created twice rather than two bays being compared, so the
    // record is compared against itself and a second field cannot hide a
    // difference in the first. Writing the record is not a reason to touch a
    // directory, so the one the first run created goes.
    fs::remove_dir_all(&bay).expect("removes the bay");
    let (moved, stderr) = success_reporting(&run_in(
        directory.path(),
        &["create", "fix-retry", "--cd", "--json"],
    ));

    assert_eq!(without_created_at(&plain), without_created_at(&moved));
    assert!(
        stderr.starts_with(CREATE_NOT_MOVED_WARNING),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn create_refuses_cd_and_no_cd_together() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(
        directory.path(),
        &["create", "fix-retry", "--cd", "--no-cd"],
    ));

    assert!(
        stderr.contains("the argument '--cd' cannot be used with '--no-cd'"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !workbays_root(directory.path()).join("fix-retry").exists(),
        "a refused command created the bay"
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

#[test]
fn list_reports_live_bays_in_name_order() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "zebra"]));
    success(&run_in(directory.path(), &["create", "alpha"]));
    let root = workbays_root(directory.path());
    let alpha = manifest_field(&root.join("alpha"), "created_at");
    let zebra = manifest_field(&root.join("zebra"), "created_at");

    let stdout = success(&run_in(directory.path(), &["list"]));

    assert_eq!(
        stdout,
        format!(
            "  Name   Created     Summary\n  alpha  {}  -\n  zebra  {}  -\n\n2 bays in ~/workbays\n",
            &alpha[..10],
            &zebra[..10]
        )
    );
}

#[test]
fn create_writes_the_agent_instructions() {
    let directory = TempDir::new().expect("temp dir");

    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let bay = workbays_root(directory.path()).join("fix-retry");
    assert_eq!(
        fs::read_to_string(bay.join(agent::INSTRUCTIONS_FILE_NAME))
            .expect("reads the instructions"),
        agent::instructions()
    );
    assert!(
        !bay.join(".agents").exists(),
        "the skill was written into the bay"
    );
}

#[test]
fn create_warns_when_the_installed_stub_is_older() {
    let directory = TempDir::new().expect("temp dir");
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("0"));

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "warning: the installed workbay skill is revision 0, older than the revision {} bundled with bay {}. Run bay skills update to refresh it\n",
            workbay().revision(),
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn create_warns_when_the_installed_stub_is_newer() {
    let directory = TempDir::new().expect("temp dir");
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("9"));

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "warning: the installed workbay skill is revision 9, newer than the revision {} bundled with bay {}. It was installed by a newer version of bay. Run bay skills update --force to downgrade it\n",
            workbay().revision(),
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn create_warns_when_the_installed_stub_is_unrecognised() {
    let directory = TempDir::new().expect("temp dir");
    write_stub_at(&directory.path().join(".agents"), "different");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        "warning: the installed workbay skill at ~/.agents/skills/workbay/SKILL.md is unrecognised (the file has no readable frontmatter); run bay skills install --force to replace it, or remove the path by hand when --force cannot\n"
    );
}

#[cfg(unix)]
#[test]
fn create_warns_when_the_skill_directory_link_is_dangling() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let skill_directory = directory
        .path()
        .join(".agents")
        .join("skills")
        .join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(directory.path().join("missing"), &skill_directory)
        .expect("creates the directory link");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        "warning: the installed workbay skill at ~/.agents/skills/workbay/SKILL.md is unrecognised (the skill directory is a symbolic link whose target is missing); run bay skills install --force to replace it, or remove the path by hand when --force cannot\n"
    );
}

#[test]
fn create_ignores_a_stray_stub_for_the_guide_without_one() {
    let directory = TempDir::new().expect("temp dir");
    let path = directory
        .path()
        .join(".agents")
        .join("skills")
        .join("workbay-admin")
        .join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    fs::write(&path, "different").expect("writes the skill");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(stderr, "");
}

#[test]
fn create_warns_for_every_unrecognised_stub() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join(".agents");
    write_stub_at(&store, "different");
    let other = agent::Skill::find("working-in-a-bay").expect("the conduct skill is bundled");
    let path = store.join("skills").join(other.name).join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    fs::write(
        &path,
        "---\nname: \"working-in-a-bay\"\ndescription: \"A conduct skill\"\nmetadata:\n  version: \"one\"\n---\n",
    )
    .expect("writes the skill");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        "warning: the installed workbay skill at ~/.agents/skills/workbay/SKILL.md is unrecognised (the file has no readable frontmatter); run bay skills install --force to replace it, or remove the path by hand when --force cannot\n\
         warning: the installed working-in-a-bay skill at ~/.agents/skills/working-in-a-bay/SKILL.md is unrecognised (the file records revision \"one\", which is not an integer); run bay skills install --force to replace it, or remove the path by hand when --force cannot\n"
    );
}

#[test]
fn create_keeps_the_stale_skill_warning_off_json_stdout() {
    let directory = TempDir::new().expect("temp dir");
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("0"));

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["create", "fix-retry", "--json"],
    ));

    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["slug"], serde_json::json!("fix-retry"));
    assert!(
        stderr.starts_with("warning: the installed workbay skill is revision 0"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn create_is_quiet_when_the_installed_stub_is_current() {
    let directory = TempDir::new().expect("temp dir");
    write_stub_at(&directory.path().join(".agents"), workbay().stub());

    success(&run_in(directory.path(), &["create", "fix-retry"]));
}

#[test]
fn create_warns_about_the_installed_stubs_by_default() {
    let directory = TempDir::new().expect("temp dir");
    // A configuration file that names none of the settings still leaves the
    // default in place, so the check runs.
    write_config(directory.path(), "workbays_root = \"~/workbays\"\n");
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("0"));

    let (_, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert!(
        stderr.starts_with("warning: the installed workbay skill is revision 0"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn create_warns_when_the_skill_check_is_asked_for_explicitly() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = true\n");
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("0"));

    let (_, stderr) = success_reporting(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(
        stderr,
        format!(
            "warning: the installed workbay skill is revision 0, older than the revision {} bundled with bay {}. Run bay skills update to refresh it\n",
            workbay().revision(),
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn create_says_nothing_about_skills_when_the_check_is_off() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = false\n");
    // Every state that warns, so a check that ran at all would be visible.
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("0"));
    let other = agent::Skill::find("working-in-a-bay").expect("the conduct skill is bundled");
    let path = directory
        .path()
        .join(".agents")
        .join("skills")
        .join(other.name)
        .join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    fs::write(&path, "different").expect("writes the skill");

    let stdout = success(&run_in(directory.path(), &["create", "fix-retry"]));

    // Nothing was read, so the bay was created without a warning. A read that
    // failed would be silent too, which is why the store is left in every state
    // that would otherwise report something.
    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");
}

#[test]
fn create_keeps_the_skill_check_off_with_json() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = false\n");
    write_stub_at(&directory.path().join(".agents"), &stub_with_revision("9"));

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["create", "fix-retry", "--json"],
    ));

    assert_eq!(stderr, "");
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["slug"], serde_json::json!("fix-retry"));
}
