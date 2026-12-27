use std::fs;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn close_rejects_an_invalid_slug_before_the_configuration() {
    let directory = TempDir::new().expect("temp dir");

    // With no usable HOME the configuration cannot be resolved either, so the
    // slug error proves which of the two is checked first.
    let stderr = failure(&run_without_home(
        directory.path(),
        &["close", "--bay", "Fix-Retry"],
    ));

    assert!(
        stderr.starts_with("bay: invalid slug \"Fix-Retry\":"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn restore_returns_the_bay_to_the_root() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("notes.md"), "scratch").expect("writes a file");
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived_at = manifest_field(&only_archived(directory.path()), "archived_at");
    let name = format!("{}-fix-retry", archive_stamp(&archived_at));

    let stdout = success(&run_in(directory.path(), &["restore", &name]));

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert_eq!(
        fs::read_to_string(bay.join("notes.md")).expect("reads"),
        "scratch"
    );
    assert!(
        !workbays_root(directory.path())
            .join(".archive")
            .join(&name)
            .exists(),
        "the archive entry was left behind"
    );
    let text = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");
    let manifest: serde_json::Value = serde_json::from_str(&text).expect("parses the manifest");
    assert!(
        manifest.get("archived_at").is_none(),
        "the restored bay still records an archive date"
    );
}

#[test]
fn restore_prints_the_restored_bay_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived_at = manifest_field(&only_archived(directory.path()), "archived_at");
    let name = format!("{}-fix-retry", archive_stamp(&archived_at));

    let stdout = success(&run_in(directory.path(), &["restore", &name, "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay,
            "version": 1,
            "slug": "fix-retry",
            "created_at": created_at,
        })
    );
}

#[test]
fn restore_uses_an_archive_entry_whose_name_carries_no_date() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let archive = workbays_root(directory.path()).join(".archive");
    fs::create_dir_all(&archive).expect("creates the archive");
    fs::rename(&bay, archive.join("fix-retry")).expect("moves the bay into the archive by hand");

    let stdout = success(&run_in(directory.path(), &["restore", "fix-retry"]));

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(bay.is_dir(), "the bay was not restored");
}

#[test]
fn restore_refuses_a_name_the_root_already_holds() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived = only_archived(directory.path());
    let archived_at = manifest_field(&archived, "archived_at");
    let name = format!("{}-fix-retry", archive_stamp(&archived_at));
    fs::remove_file(archived.join(".workbay.lock")).expect("removes the lock file");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let before = snapshot(directory.path());

    let stderr = failure(&run_in(directory.path(), &["restore", &name]));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot restore to {}: it already exists\n",
            bay.display()
        )
    );
    assert_eq!(
        before,
        snapshot(directory.path()),
        "a refused restore changed the working tree"
    );
    assert!(
        !archived.join(".workbay.lock").exists(),
        "a refused restore created a lock file in the archive"
    );
}

#[test]
fn a_restored_bay_reports_without_an_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived_at = manifest_field(&only_archived(directory.path()), "archived_at");
    let name = format!("{}-fix-retry", archive_stamp(&archived_at));
    success(&run_in(directory.path(), &["restore", &name]));

    let (stdout, _) = success_reporting(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn restore_rejects_a_name_that_is_not_a_directory_name() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(directory.path(), &["restore", "../fix-retry"]));

    assert_eq!(
        stderr,
        "bay: invalid archived bay name \"../fix-retry\": use the name of a directory in the archive, such as 20261117T221412Z-fix-retry\n"
    );
}

#[test]
fn restore_rejects_an_invalid_name_before_the_configuration() {
    let directory = TempDir::new().expect("temp dir");

    // With no usable HOME the configuration cannot be resolved either, so the
    // name error proves which of the two is checked first.
    let stderr = failure(&run_without_home(
        directory.path(),
        &["restore", "../fix-retry"],
    ));

    assert!(
        stderr.starts_with("bay: invalid archived bay name"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn restore_fails_for_an_archive_entry_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let archive = workbays_root(directory.path()).join(".archive");
    fs::create_dir_all(&archive).expect("creates the archive");
    let entry = archive.join("20261120T010203Z-fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["restore", "20261120T010203Z-fix-retry"],
    ));

    assert_eq!(stderr, format!("bay: no bay at {}\n", entry.display()));
}

#[test]
fn restore_warns_about_a_manifest_version_it_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived = only_archived(directory.path());
    fs::write(
        archived.join("workbay.json"),
        format!("{{\"version\": 2, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes a newer manifest");
    let name = archived
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["restore", &name]));

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "warning: {} was written as manifest version 2; this version of bay understands version 1\n",
            bay.join("workbay.json").display()
        )
    );
    let text = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");
    let manifest: serde_json::Value = serde_json::from_str(&text).expect("parses the manifest");
    assert_eq!(manifest["version"], serde_json::json!(2));
    assert!(
        manifest.get("archived_at").is_none(),
        "the restored bay still records an archive date"
    );
}

#[test]
fn restore_with_cd_moves_the_shell_into_the_restored_bay() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["restore", &name, "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        directive_target(&directive),
        workbays_root(directory.path()).join("fix-retry")
    );
}

#[test]
fn restore_follows_the_bay_out_of_the_archive_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());
    let entry = only_archived(directory.path());
    let live = workbays_root(directory.path()).join("fix-retry");

    // Nothing asks for the move, but the shell is standing in the directory the
    // restore renames, so it follows the bay rather than holding a path that no
    // longer exists.
    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&entry)
            .args(["restore", &name])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(directive_target(&directive), live);
}

#[test]
fn restore_follows_the_bay_from_a_directory_inside_the_entry() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());
    let nested = only_archived(directory.path())
        .join("project-x")
        .join("src");
    fs::create_dir_all(&nested).expect("creates a directory inside the entry");
    let live = workbays_root(directory.path()).join("fix-retry");

    // The working directory does not have to be the entry itself: everything
    // below it is renamed with the bay.
    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&nested)
            .args(["restore", &name])
            .output()
            .expect("failed to run bay"),
    );

    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(directive_target(&directive), live);
}

#[test]
fn restore_from_inside_the_entry_with_json_still_moves_the_shell() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());
    let entry = only_archived(directory.path());
    let live = workbays_root(directory.path()).join("fix-retry");

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&entry)
            .args(["restore", &name, "--json"])
            .output()
            .expect("failed to run bay"),
    );

    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["path"], serde_json::json!(live));
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(directive_target(&directive), live);
}

#[test]
fn restore_without_the_integration_warns_that_the_shell_was_left_behind() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let entry = only_archived(directory.path());

    // The move the shell needs cannot happen, so the command says both that the
    // working directory is gone and why the shell did not follow.
    let (_, stderr) = success_reporting(&run_from(directory.path(), &entry, &["restore", &name]));

    assert_eq!(
        stderr,
        format!(
            "{RESTORE_LEFT_BEHIND_WARNING}{RESTORE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
}

#[test]
fn restore_with_no_cd_declines_to_follow_the_bay() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());
    let entry = only_archived(directory.path());

    let (_, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .current_dir(&entry)
            .args(["restore", &name, "--no-cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stderr, RESTORE_LEFT_BEHIND_WARNING);
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a run that declined the move asked the shell to change directory"
    );
}

#[test]
fn restore_moves_the_shell_when_the_configuration_asks_for_it() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_restore = true\n");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["restore", &name])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        directive_target(&directive),
        workbays_root(directory.path()).join("fix-retry")
    );
}

#[test]
fn restore_with_no_cd_leaves_the_shell_where_the_configuration_would_move_it() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_restore = true\n");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["restore", &name, "--no-cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a run that declined the move asked the shell to change directory"
    );
}

#[test]
fn restore_leaves_the_shell_where_it_is_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let directive = directive_file(directory.path());

    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &directive)
            .args(["restore", &name])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "an unconfigured restore asked the shell to change directory"
    );
}

#[test]
fn restore_warns_that_the_shell_did_not_move_and_which_bay_it_restored() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());

    // No directive file is in the environment, which is what a run without the
    // shell integration gets. The bay is still restored, so the command succeeds
    // and the warning has to name the bay for a reader who sees only stderr.
    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["restore", &name, "--cd"]));

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "{RESTORE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
    assert!(
        workbays_root(directory.path())
            .join("fix-retry")
            .join("workbay.json")
            .is_file(),
        "the bay was not restored"
    );
}

#[test]
fn restore_warns_when_the_configuration_asked_for_a_move_it_could_not_make() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "cd_after_restore = true\n");
    let name = archived_bay(directory.path());

    // The warning is about a move that could not happen, not about who asked for
    // it, so a configured move reports exactly what an explicit one does.
    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["restore", &name]));

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "{RESTORE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
}

#[test]
fn restore_reports_a_directive_variable_that_names_no_usable_file() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
    let missing = directory.path().join("missing");

    // The wrapper creates the file before it runs the command, so a variable that
    // names nothing means no shell is listening for this run, whatever set it.
    let (stdout, stderr) = success_reporting(
        &bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &missing)
            .args(["restore", &name, "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert_eq!(
        stderr,
        format!(
            "{RESTORE_NOT_MOVED_WARNING}{}\n",
            workbay::completion::NO_SHELL_REASON
        )
    );
    assert!(!missing.exists(), "restore created the directive file");
}

#[cfg(unix)]
#[test]
fn restore_warns_when_it_cannot_write_the_directive() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());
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
            .args(["restore", &name, "--cd"])
            .output()
            .expect("failed to run bay"),
    );

    assert_eq!(stdout, "✓ Restored bay fix-retry to ~/workbays/fix-retry\n");
    assert!(
        stderr.starts_with(&format!(
            "{RESTORE_NOT_MOVED_WARNING}writing the shell directive "
        )),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains(&directive.display().to_string()),
        "the warning did not name the directive file: {stderr}"
    );
}

#[test]
fn restore_with_cd_leaves_the_json_record_unchanged() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());

    let plain = success(&run_in(directory.path(), &["restore", &name, "--json"]));

    // The same bay is restored twice rather than two bays being compared, so the
    // record is compared against itself and a second field cannot hide a
    // difference in the first. Writing the record is not a reason to leave the
    // bay restored, so the bay is closed again to restore it a second time.
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived_at = manifest_field(&only_archived(directory.path()), "archived_at");
    let name = format!("{}-fix-retry", archive_stamp(&archived_at));
    let (moved, stderr) = success_reporting(&run_in(
        directory.path(),
        &["restore", &name, "--cd", "--json"],
    ));

    assert_eq!(without_created_at(&plain), without_created_at(&moved));
    assert!(
        stderr.starts_with(RESTORE_NOT_MOVED_WARNING),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn restore_refuses_cd_and_no_cd_together() {
    let directory = TempDir::new().expect("temp dir");
    let name = archived_bay(directory.path());

    let stderr = failure(&run_in(
        directory.path(),
        &["restore", &name, "--cd", "--no-cd"],
    ));

    assert!(
        stderr.contains("the argument '--cd' cannot be used with '--no-cd'"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        only_archived(directory.path())
            .join("workbay.json")
            .is_file(),
        "a refused command restored the bay"
    );
}

#[test]
fn status_from_inside_the_archive_reports_the_archive() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "--bay", "fix-retry"],
    ));
    let archived = only_archived(directory.path());

    let stderr = failure(&run_from(directory.path(), &archived, &["status"]));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: it is the archive, and an archived bay is not a target\n",
            workbays_root(directory.path()).join(".archive").display()
        )
    );
}
