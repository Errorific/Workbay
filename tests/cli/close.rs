use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn close_warns_about_a_project_stored_only_in_a_local_checkout() {
    let directory = TempDir::new().expect("temp dir");
    bay_with_local_only_project(directory.path());

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("the output is not JSON");

    assert_eq!(
        value["warnings"],
        serde_json::json!([
            "no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine"
        ])
    );
    assert_eq!(value["discarded"], serde_json::json!(null));
    assert_eq!(
        stderr,
        "warning: no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine\n"
    );
}

#[test]
fn close_forced_on_a_local_only_project_says_nothing_about_storage() {
    let directory = TempDir::new().expect("temp dir");
    let (_bay, project) = bay_with_local_only_project(directory.path());

    fs::write(project.join("README.md"), "changed\n").expect("modifies a tracked file");

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force", "--json"],
    ));
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("the warning spoiled the JSON on stdout");

    assert_eq!(
        value["discarded"],
        serde_json::json!("no-origin has 1 uncommitted change")
    );
    assert_eq!(value["warnings"], serde_json::json!([]));
    assert_eq!(
        stderr,
        "warning: forced close archived work that is not stored anywhere else: no-origin has 1 uncommitted change\n"
    );
}

#[test]
fn close_refuses_a_bay_with_a_project_it_cannot_inspect() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    fs::remove_dir_all(project.join(".git")).expect("removes the git directory");
    fs::write(project.join(".git"), "gitdir: ../elsewhere\n").expect("writes the git file");

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: project-x cannot be inspected: its git directory is not a directory inside it, so it is a linked worktree, a submodule, or git cannot read it; use --force to archive it anyway\n",
            bay.display()
        )
    );
    assert!(bay.is_dir(), "a refused close moved the bay");
}

#[test]
fn close_refuses_a_bay_holding_work_and_changes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");

    fs::write(project.join("README.md"), "changed\n").expect("modifies a tracked file");

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: project-x has 1 uncommitted change; use --force to archive it anyway\n",
            bay.display()
        )
    );
    assert!(bay.is_dir(), "a refused close moved the bay");
    assert!(
        !workbays_root(directory.path()).join(".archive").exists(),
        "a refused close created the archive"
    );
    assert_eq!(
        manifest,
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        "a refused close rewrote the manifest"
    );
}

#[test]
fn close_forced_archives_a_dirty_bay_and_says_what_it_discarded() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());

    fs::write(project.join("README.md"), "changed\n").expect("modifies a tracked file");

    let (_, stderr) = success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force"],
    ));

    assert_eq!(
        stderr,
        "warning: forced close archived work that is not stored anywhere else: project-x has 1 uncommitted change\n"
    );
    assert!(!bay.exists(), "the bay was left in the root");
    assert!(only_archived(directory.path()).is_dir());
}

#[test]
fn close_archives_the_bay_named_on_the_command_line() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("notes.md"), "scratch").expect("writes a file");

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));

    let archived = only_archived(directory.path());
    let archived_at = manifest_field(&archived, "archived_at");
    assert_eq!(
        archived.file_name().expect("a name"),
        format!("{}-fix-retry", archive_stamp(&archived_at)).as_str()
    );
    assert_eq!(
        stdout,
        format!(
            "✓ Archived bay fix-retry to ~/workbays/.archive/{}\n",
            archived.file_name().expect("a name").display()
        )
    );
    assert!(!bay.exists(), "the bay was left in the root");
    assert_eq!(
        fs::read_to_string(archived.join("notes.md")).expect("reads"),
        "scratch"
    );
}

#[test]
fn close_targets_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let nested = bay.join("project-x").join("src");
    fs::create_dir_all(&nested).expect("creates the nested directory");

    let (_, stderr) = success_reporting(&run_from(directory.path(), &nested, &["close"]));

    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
    assert!(!bay.exists(), "the bay was left in the root");
    assert!(only_archived(directory.path()).is_dir());
}

#[test]
fn close_prints_the_archived_bay_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let created_at = manifest_field(
        &workbays_root(directory.path()).join("fix-retry"),
        "created_at",
    );

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("the output is not JSON");

    let archived = only_archived(directory.path());
    let archived_at = manifest_field(&archived, "archived_at");
    assert_eq!(
        value,
        serde_json::json!({
            "path": archived,
            "version": 1,
            "slug": "fix-retry",
            "created_at": created_at,
            "archived_at": archived_at,
            "discarded": null,
            "warnings": [],
        })
    );
}

#[test]
fn close_from_inside_the_bay_still_prints_parseable_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (stdout, stderr) = success_reporting(&run_from(
        directory.path(),
        &bay,
        &["close", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("the warnings spoiled the JSON on stdout");

    assert_eq!(
        value["path"],
        serde_json::json!(only_archived(directory.path()))
    );
    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
}

#[test]
fn close_takes_the_shell_out_of_the_archive_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(
        stdout.starts_with("✓ Archived bay fix-retry to "),
        "unexpected stdout: {stdout}"
    );
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        directive_target(&directive),
        directory.path(),
        "a close from inside the bay did not move the shell home"
    );
}

#[test]
fn close_from_outside_the_bay_writes_no_directive() {
    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["close", "--bay", "fix-retry", "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a close the shell was not inside asked the shell to change directory"
    );
}

#[test]
fn close_with_cd_warns_that_the_shell_did_not_move() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    // No directive file is in the environment, which is what a run without the
    // shell integration gets. The bay is still archived, so the command
    // succeeds and says both that the shell is in the archive and why it could
    // not be moved out of it.
    let (_, stderr) = success_reporting(&run_from(
        directory.path(),
        &bay,
        &["close", "--bay", "fix-retry", "--cd"],
    ));

    assert_eq!(
        stderr,
        format!(
            "{CLOSE_LEFT_BEHIND_WARNING}{}",
            close_not_moved_warning(directory.path(), workbay::completion::NO_SHELL_REASON)
        )
    );
}

#[test]
fn close_warns_when_the_configuration_asked_for_a_move_it_could_not_make() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_close = true\n");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    // The warning is about a move that could not happen, not about who asked
    // for it, so a configured move reports exactly what an explicit one does.
    let (_, stderr) = success_reporting(&run_from(
        directory.path(),
        &bay,
        &["close", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "{CLOSE_LEFT_BEHIND_WARNING}{}",
            close_not_moved_warning(directory.path(), workbay::completion::NO_SHELL_REASON)
        )
    );
}

#[test]
fn close_that_stayed_at_the_default_says_nothing_about_a_move_it_could_not_make() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    // Nothing asked for the move, so the only thing worth saying is that the
    // working directory now points into the archive.
    let (_, stderr) = success_reporting(&run_from(
        directory.path(),
        &bay,
        &["close", "--bay", "fix-retry"],
    ));

    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
}

#[test]
fn close_with_no_cd_leaves_the_shell_where_the_configuration_would_move_it() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_close = true\n");
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry", "--no-cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a run that declined the move asked the shell to change directory"
    );
}

#[test]
fn close_leaves_the_shell_where_the_configuration_declines_to_move_it() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_close = false\n");
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        ""
    );
}

#[test]
fn close_with_cd_moves_the_shell_the_configuration_declines_to_move() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_close = false\n");
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry", "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        directive_target(&directive),
        directory.path(),
        "--cd did not override a configuration that declined the move"
    );
}

#[test]
fn close_from_inside_the_bay_with_json_still_moves_the_shell() {
    let directory = TempDir::new().expect("temp dir");
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    // The record is for a tool, and the directive is a separate channel, so
    // asking for JSON changes neither the move nor the shell that gets it.
    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry", "--json"])
            .output()
            .expect("failed to run bay"),
    );

    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["path"],
        serde_json::json!(only_archived(directory.path()))
    );
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(directive_target(&directive), directory.path());
}

#[test]
fn close_warns_about_a_configured_directory_that_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let file = directory.path().join("scratch");
    fs::write(&file, "not a directory\n").expect("writes a file where the target belongs");
    write_config(
        directory.path(),
        &format!(
            "cd_after_close = true\ncd_after_close_target = \"{}\"\n",
            file.display()
        ),
    );
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(
        stderr.contains(&format!("{} is not a directory", file.display())),
        "unexpected stderr: {stderr}"
    );
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        ""
    );
}

#[test]
fn close_advises_the_home_directory_when_the_configured_one_cannot_be_used() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("scratch");
    write_config(
        directory.path(),
        &format!("cd_after_close_target = \"{}\"\n", missing.display()),
    );
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    // The move stays quiet here, because nothing asked for it. The advice
    // cannot name a directory the command has just found unusable, so it names
    // the home directory the shell would have gone to.
    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        ""
    );
}

#[test]
fn close_advises_the_configured_directory_when_the_move_is_declined() {
    let directory = TempDir::new().expect("temp dir");
    let elsewhere = directory.path().join("scratch");
    fs::create_dir_all(&elsewhere).expect("creates the directory to move into");
    write_config(
        directory.path(),
        &format!("cd_after_close_target = \"{}\"\n", elsewhere.display()),
    );
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry", "--no-cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(
        stderr,
        "warning: the working directory was inside the bay, so it now points into the archive; run cd ~/scratch to leave it\n"
    );
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        ""
    );
}

#[test]
fn close_stays_quiet_about_a_move_only_the_target_asked_for() {
    let directory = TempDir::new().expect("temp dir");
    let elsewhere = directory.path().join("scratch");
    fs::create_dir_all(&elsewhere).expect("creates the directory to move into");
    write_config(
        directory.path(),
        &format!("cd_after_close_target = \"{}\"\n", elsewhere.display()),
    );
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    // No directive file, so the shell cannot be moved. Naming a destination is
    // not asking for the move, so this prints the warning an unconfigured close
    // prints, with the configured destination named as where to go.
    let (_, stderr) = success_reporting(&run_from(
        directory.path(),
        &bay,
        &["close", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "warning: the working directory was inside the bay, so it now points into the archive; run cd ~/scratch to leave it\n"
    );
}

#[test]
fn close_refuses_cd_and_no_cd_together() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_from(
        directory.path(),
        &bay,
        &["close", "--bay", "fix-retry", "--cd", "--no-cd"],
    ));

    assert!(
        stderr.contains("the argument '--cd' cannot be used with '--no-cd'"),
        "unexpected stderr: {stderr}"
    );
    assert!(bay.is_dir(), "a malformed close archived the bay anyway");
}

#[test]
fn close_moves_the_shell_to_the_configured_directory() {
    let directory = TempDir::new().expect("temp dir");
    let elsewhere = directory.path().join("scratch");
    fs::create_dir_all(&elsewhere).expect("creates the directory to move into");
    write_config(
        directory.path(),
        &format!("cd_after_close_target = \"{}\"\n", elsewhere.display()),
    );
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(directive_target(&directive), elsewhere);
}

#[test]
fn close_warns_about_a_configured_directory_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("scratch");
    write_config(
        directory.path(),
        &format!(
            "cd_after_close = true\ncd_after_close_target = \"{}\"\n",
            missing.display()
        ),
    );
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&bay)
            .args(["close", "--bay", "fix-retry"])
            .output()
            .expect("failed to run bay"),
    );

    assert!(
        stderr.starts_with(CLOSE_LEFT_BEHIND_WARNING),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("warning: archived bay fix-retry at "),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains(&format!("{} cannot be entered", missing.display())),
        "unexpected stderr: {stderr}"
    );
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a close with nowhere to move asked the shell to change directory"
    );
}

#[test]
fn close_without_a_home_says_where_the_shell_belongs() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\ncd_after_close = true\n",
            root.display()
        ),
    );
    let directive = directive_file(directory.path());
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = root.join("fix-retry");

    let output = bay_command(directory.path())
        .env_remove("HOME")
        .env("BAY_DIRECTIVE_FILE", &directive)
        .current_dir(&bay)
        .args(["close", "--bay", "fix-retry"])
        .output()
        .expect("failed to run bay");
    let (_, stderr) = success_reporting(&output);

    assert!(
        stderr.starts_with("warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it\n"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("cd_after_close_target uses ~ but HOME is not set to an absolute path"),
        "unexpected stderr: {stderr}"
    );
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        ""
    );
}

#[test]
fn close_warns_about_a_manifest_version_it_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        format!("{{\"version\": 2, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes a newer manifest");

    let (_, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));

    let archived = only_archived(directory.path());
    assert_eq!(
        stderr,
        format!(
            "warning: {} was written as manifest version 2; this version of bay understands version 1\n",
            archived.join("workbay.json").display()
        )
    );
    let text = fs::read_to_string(archived.join("workbay.json")).expect("reads the manifest");
    let manifest: serde_json::Value = serde_json::from_str(&text).expect("parses");
    assert_eq!(manifest["version"], serde_json::json!(2));
    assert!(
        manifest["archived_at"].is_string(),
        "the archive date was not recorded on a manifest from a later version"
    );
}

#[test]
fn close_forced_json_carries_what_it_discarded() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "changed\n").expect("modifies a tracked file");

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force", "--json"],
    ));
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("the warning spoiled the JSON on stdout");

    let archived = only_archived(directory.path());
    let archived_at = manifest_field(&archived, "archived_at");
    assert_eq!(
        value,
        serde_json::json!({
            "path": archived,
            "version": 1,
            "slug": "fix-retry",
            "created_at": created_at,
            "archived_at": archived_at,
            "discarded": "project-x has 1 uncommitted change",
            "warnings": [],
        })
    );
    assert_eq!(
        stderr,
        "warning: forced close archived work that is not stored anywhere else: project-x has 1 uncommitted change\n"
    );
}

#[test]
fn close_forced_archives_a_clean_bay_without_a_warning() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    success(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry", "--force"],
    ));

    assert!(
        !workbays_root(directory.path()).join("fix-retry").exists(),
        "the bay was left in the root"
    );
    assert!(only_archived(directory.path()).is_dir());
}

#[test]
fn close_fails_for_a_bay_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");
    let bay = root.join("fix-retry");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));

    assert_eq!(stderr, format!("bay: no bay at {}\n", bay.display()));
    assert!(
        !root.join(".archive").exists(),
        "a failed close created the archive"
    );
}

#[test]
fn close_for_a_missing_bay_changes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let before = snapshot(directory.path());

    failure(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "not-a-bay"],
    ));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "a failed close changed the working tree"
    );
}
