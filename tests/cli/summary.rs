use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

use crate::support::*;

/// Runs `bay` with `input` piped on standard input.
fn run_with_input(directory: &Path, working: &Path, arguments: &[&str], input: &str) -> Output {
    let mut child = bay_command(directory)
        .current_dir(working)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run bay");
    child
        .stdin
        .as_mut()
        .expect("stdin is piped")
        .write_all(input.as_bytes())
        .expect("writes stdin");
    child.wait_with_output().expect("waits for bay")
}

#[test]
fn create_records_summary_and_description_and_omits_unset_fields_from_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "create",
            "fix-retry",
            "--summary",
            "  Retry failed invoice imports  ",
            "--description",
            "Investigate the retry path.\nAdd a regression test.",
            "--json",
        ],
    ));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is JSON");
    assert_eq!(record["summary"], "Retry failed invoice imports");
    assert_eq!(
        record["description"],
        "Investigate the retry path.\nAdd a regression test."
    );
    let bay = workbays_root(directory.path()).join("fix-retry");
    assert!(bay.join(".workbay.lock").exists());
    assert_eq!(
        manifest_field(&bay, "summary"),
        "Retry failed invoice imports"
    );
    assert_eq!(
        manifest_field(&bay, "description"),
        "Investigate the retry path.\nAdd a regression test."
    );

    let plain = success(&run_in(directory.path(), &["create", "plain", "--json"]));
    let record: serde_json::Value = serde_json::from_str(&plain).expect("stdout is JSON");
    assert!(record.get("summary").is_none());
    assert!(record.get("description").is_none());
}

#[test]
fn create_reads_a_description_from_stdin_and_validates_before_creating() {
    let directory = TempDir::new().expect("temp dir");

    let output = run_with_input(
        directory.path(),
        directory.path(),
        &["create", "fix-retry", "--description", "-"],
        "  First line\n\nSecond line\n",
    );
    let stdout = success(&output);
    assert!(stdout.contains("✓ Created bay fix-retry"));
    let bay = workbays_root(directory.path()).join("fix-retry");
    assert_eq!(
        manifest_field(&bay, "description"),
        "First line\n\nSecond line"
    );

    let stderr = failure(&run_in(
        directory.path(),
        &["create", "empty-summary", "--summary", "bad\nline"],
    ));
    assert!(
        stderr.contains("summary contains a control character"),
        "{stderr}"
    );
    assert!(
        !workbays_root(directory.path())
            .join("empty-summary")
            .exists()
    );

    let stderr = failure(&run_in(
        directory.path(),
        &["create", "empty-description", "--description", "bad\u{7}"],
    ));
    assert!(
        stderr.contains("description contains a control character other than a newline or tab"),
        "{stderr}"
    );
    assert!(
        !workbays_root(directory.path())
            .join("empty-description")
            .exists()
    );

    let output = run_with_input(
        directory.path(),
        directory.path(),
        &["create", "empty-stdin", "--description", "-"],
        " \n\t ",
    );
    let stderr = failure(&output);
    assert_eq!(stderr, "bay: description must not be empty\n");
    assert!(!workbays_root(directory.path()).join("empty-stdin").exists());
}

#[test]
fn summary_and_description_target_the_working_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "alpha"]));
    success(&run_in(directory.path(), &["create", "beta"]));
    let root = workbays_root(directory.path());
    let beta = root.join("beta");

    let stdout = success(&run_from(
        directory.path(),
        &beta,
        &["summary", "set", "  Beta summary  "],
    ));
    assert_eq!(stdout, "✓ Set summary for bay beta\n");
    assert_eq!(
        success(&run_from(directory.path(), &beta, &["summary"])),
        "Beta summary\n"
    );
    let stdout = success(&run_with_input(
        directory.path(),
        directory.path(),
        &["description", "set", "--bay", "beta"],
        "  First\n\nSecond  ",
    ));
    assert_eq!(stdout, "✓ Set description for bay beta\n");
    assert_eq!(
        success(&run_in(directory.path(), &["description", "--bay", "beta"])),
        "First\n\nSecond\n"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["summary", "set", "--bay", "alpha", "Alpha summary"],
    ));
    assert_eq!(stdout, "✓ Set summary for bay alpha\n");
    assert_eq!(
        success(&run_in(directory.path(), &["summary", "--bay", "alpha"])),
        "Alpha summary\n"
    );
    let stderr = failure(&run_in(
        directory.path(),
        &["description", "--bay", "alpha"],
    ));
    assert_eq!(stderr, "bay: description is not set for bay alpha\n");

    let stdout = success(&run_in(
        directory.path(),
        &["summary", "clear", "--bay", "beta"],
    ));
    assert_eq!(stdout, "✓ Cleared summary for bay beta\n");
    assert_eq!(
        success(&run_in(
            directory.path(),
            &["summary", "clear", "--bay", "beta"],
        )),
        "✓ Cleared summary for bay beta\n"
    );
    let stdout = success(&run_in(
        directory.path(),
        &["description", "clear", "--bay", "beta"],
    ));
    assert_eq!(stdout, "✓ Cleared description for bay beta\n");
    assert_eq!(
        success(&run_in(
            directory.path(),
            &["description", "clear", "--bay", "beta"],
        )),
        "✓ Cleared description for bay beta\n"
    );
}

#[test]
fn summary_and_description_support_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "beta"]));
    let beta = workbays_root(directory.path()).join("beta");

    let stdout = success(&run_from(
        directory.path(),
        &beta,
        &["summary", "set", "  Beta summary  "],
    ));
    assert_eq!(stdout, "✓ Set summary for bay beta\n");
    let stdout = success(&run_from(directory.path(), &beta, &["summary", "--json"]));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
    assert_eq!(record["slug"], "beta");
    assert_eq!(record["summary"], "Beta summary");
    assert!(record.get("description").is_none());

    let stdout = success(&run_with_input(
        directory.path(),
        directory.path(),
        &["description", "set", "--bay", "beta"],
        "  First\n\nSecond  ",
    ));
    assert_eq!(stdout, "✓ Set description for bay beta\n");

    let stdout = success(&run_in(
        directory.path(),
        &["summary", "clear", "--bay", "beta", "--json"],
    ));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
    assert!(record.get("summary").is_none());
    assert_eq!(record["description"], "First\n\nSecond");
}

#[test]
fn unset_getters_fail_with_empty_stdout_even_with_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    for (arguments, field) in [
        (vec!["summary"], "summary"),
        (vec!["summary", "--json"], "summary"),
        (vec!["description"], "description"),
        (vec!["description", "--json"], "description"),
    ] {
        let output = run_from(directory.path(), &bay, &arguments);
        let stderr = failure(&output);
        assert_eq!(
            stderr,
            format!("bay: {field} is not set for bay fix-retry\n")
        );
    }
}

#[test]
fn summary_and_description_validation_errors_leave_the_bay_unchanged() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    for (arguments, expected) in [
        (vec!["summary", "set", "   "], "summary must not be empty"),
        (
            vec!["summary", "set", "line\nbreak"],
            "summary contains a control character; use a single line without tabs or line breaks",
        ),
        (
            vec!["summary", "set", "tab\there"],
            "summary contains a control character; use a single line without tabs or line breaks",
        ),
        (
            vec!["summary", "set", "line\u{2028}separator"],
            "summary contains a control character; use a single line without tabs or line breaks",
        ),
        (
            vec!["summary", "set", "line\u{2029}separator"],
            "summary contains a control character; use a single line without tabs or line breaks",
        ),
        (
            vec!["description", "set", "bell\u{0007}"],
            "description contains a control character other than a newline or tab",
        ),
        (
            vec!["description", "set", "  \n\t "],
            "description must not be empty",
        ),
    ] {
        let stderr = failure(&run_from(directory.path(), &bay, &arguments));
        assert_eq!(stderr, format!("bay: {expected}\n"));
    }

    let too_long = "é".repeat(181);
    let stderr = failure(&run_from(
        directory.path(),
        &bay,
        &["summary", "set", &too_long],
    ));
    assert_eq!(
        stderr,
        "bay: summary is 181 characters; the limit is 180 characters\n"
    );

    let text = fs::read_to_string(bay.join("workbay.json")).expect("reads manifest");
    let value: serde_json::Value = serde_json::from_str(&text).expect("manifest JSON");
    assert!(value.get("summary").is_none());
    assert!(value.get("description").is_none());

    let exact = "é".repeat(180);
    success(&run_from(
        directory.path(),
        &bay,
        &["summary", "set", &exact],
    ));
    assert_eq!(
        success(&run_from(directory.path(), &bay, &["summary"])),
        format!("{exact}\n")
    );
}

#[test]
fn empty_stdin_for_set_is_rejected() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let output = run_with_input(
        directory.path(),
        directory.path(),
        &["description", "set"],
        " \n\t ",
    );
    let stderr = failure(&output);
    assert_eq!(stderr, "bay: description must not be empty\n");
}

#[test]
fn list_shows_summary_description_fallback_and_truncation() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(
        directory.path(),
        &[
            "create",
            "alpha",
            "--summary",
            "Alpha summary",
            "--description",
            "Alpha long description",
        ],
    ));
    success(&run_in(
        directory.path(),
        &[
            "create",
            "beta",
            "--description",
            "  Beta first line\nSecond line",
        ],
    ));
    success(&run_in(directory.path(), &["create", "gamma"]));
    let long = "x".repeat(61);
    success(&run_in(
        directory.path(),
        &["create", "delta", "--summary", &long],
    ));

    let stdout = success(&run_in(directory.path(), &["list"]));
    assert!(stdout.contains("Alpha summary"), "{stdout}");
    assert!(!stdout.contains("Alpha long description"), "{stdout}");
    assert!(stdout.contains("Beta first line"), "{stdout}");
    assert!(!stdout.contains("Second line"), "{stdout}");
    assert!(
        stdout.contains(&format!("{}...", "x".repeat(57))),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|line| line.contains("gamma") && line.ends_with("  -")),
        "{stdout}"
    );

    success(&run_in(directory.path(), &["close", "--bay", "alpha"]));
    let archived = success(&run_in(directory.path(), &["list", "--archived"]));
    assert!(archived.contains("Alpha summary"), "{archived}");
}

#[test]
fn close_and_restore_preserve_summary_and_description() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(
        directory.path(),
        &[
            "create",
            "fix-retry",
            "--summary",
            "Retry failed imports",
            "--description",
            "First\nSecond",
        ],
    ));
    success(&run_in(
        directory.path(),
        &["summary", "set", "--bay", "fix-retry", "Retry imports"],
    ));
    let stdout = success(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--json"],
    ));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
    assert_eq!(record["summary"], "Retry imports");
    assert_eq!(record["description"], "First\nSecond");

    let archived = success(&run_in(directory.path(), &["list", "--archived"]));
    assert!(archived.contains("Retry imports"), "{archived}");
    let archived_entry = only_archived(directory.path());
    assert!(archived_entry.join(".workbay.lock").is_file());
    let name = archived_entry
        .file_name()
        .expect("archive name")
        .to_string_lossy()
        .into_owned();
    success(&run_in(directory.path(), &["restore", &name]));
    let restored = workbays_root(directory.path()).join("fix-retry");
    assert!(restored.join(".workbay.lock").is_file());
    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
    assert_eq!(record["summary"], "Retry imports");
    assert_eq!(record["description"], "First\nSecond");
}

#[test]
fn hand_edited_invalid_descriptions_warn_and_remain_readable() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    let summary = "a".repeat(181);
    fs::write(
        bay.join("workbay.json"),
        serde_json::json!({
            "version": 1,
            "created_at": created_at,
            "summary": summary,
            "description": "bad\u{0007}text",
        })
        .to_string(),
    )
    .expect("writes manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));
    assert!(
        stdout.contains(&format!("{}...", "a".repeat(57))),
        "{stdout}"
    );
    assert!(
        stderr.contains("summary is 181 characters; the limit is 180"),
        "{stderr}"
    );
    assert!(
        stderr.contains("description contains a control character other than a newline or tab"),
        "{stderr}"
    );

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["description", "--bay", "fix-retry", "--json"],
    ));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
    assert_eq!(record["description"], "bad\u{0007}text");
    assert!(
        stderr.contains("summary is 181 characters; the limit is 180"),
        "{stderr}"
    );
}

#[test]
fn whitespace_only_stored_fields_are_treated_as_unset_and_warn() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        serde_json::json!({
            "version": 1,
            "created_at": created_at,
            "summary": "  ",
            "description": "\n\t",
        })
        .to_string(),
    )
    .expect("writes manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));
    assert!(
        stdout
            .lines()
            .any(|line| line.contains("fix-retry") && line.ends_with("  -")),
        "{stdout}"
    );
    assert!(
        stderr.contains("summary is empty; omit the field"),
        "{stderr}"
    );
    assert!(
        stderr.contains("description is empty; omit the field"),
        "{stderr}"
    );

    let stderr = failure(&run_in(
        directory.path(),
        &["summary", "--bay", "fix-retry"],
    ));
    assert!(
        stderr.contains("summary is not set for bay fix-retry"),
        "{stderr}"
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn set_without_text_errors_when_stdin_is_a_terminal() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(
        directory.path(),
        &["create", "fix-retry", "--summary", "Keep"],
    ));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let binary = env!("CARGO_BIN_EXE_bay");
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("script");
        command.args([
            "-q",
            "/dev/null",
            binary,
            "summary",
            "set",
            "--bay",
            "fix-retry",
        ]);
        command
    } else {
        let quoted = binary.replace('\'', "'\\''");
        let mut command = Command::new("script");
        command.args([
            "-q",
            "-e",
            "-c",
            &format!("'{quoted}' summary set --bay fix-retry"),
            "/dev/null",
        ]);
        command
    };
    let output = command
        .env("XDG_CONFIG_HOME", directory.path())
        .env("HOME", directory.path())
        .env("LC_ALL", "C")
        .env_remove("BAY_DIRECTIVE_FILE")
        .current_dir(directory.path())
        .stdin(Stdio::null())
        .output()
        .expect("failed to run script");

    assert!(!output.status.success(), "the set unexpectedly succeeded");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("no summary given: pass text or pipe it on stdin"),
        "unexpected output: {combined}"
    );
    assert_eq!(manifest_field(&bay, "summary"), "Keep");
}

#[test]
fn hand_edited_untrimmed_descriptions_warn_and_read_trimmed() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        serde_json::json!({
            "version": 1,
            "created_at": created_at,
            "summary": "  Trimmed summary  ",
            "description": "  First line\nSecond line  ",
        })
        .to_string(),
    )
    .expect("writes manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));
    assert!(stdout.contains("Trimmed summary"), "{stdout}");
    assert!(
        stderr.contains("summary has surrounding whitespace"),
        "{stderr}"
    );
    assert!(
        stderr.contains("description has surrounding whitespace"),
        "{stderr}"
    );

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["summary", "--bay", "fix-retry"],
    ));
    assert_eq!(stdout, "Trimmed summary\n");
    assert!(
        stderr.contains("summary has surrounding whitespace"),
        "{stderr}"
    );
    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["description", "--bay", "fix-retry", "--json"],
    ));
    let record: serde_json::Value = serde_json::from_str(&stdout).expect("JSON");
    assert_eq!(record["description"], "First line\nSecond line");
    assert!(
        stderr.contains("description has surrounding whitespace"),
        "{stderr}"
    );
}

#[test]
fn hand_edited_line_separators_are_warned_and_not_displayed() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        serde_json::json!({
            "version": 1,
            "created_at": created_at,
            "summary": "one\u{2028}two",
            "description": "one\u{2029}two",
        })
        .to_string(),
    )
    .expect("writes manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));
    assert!(stdout.contains("one"), "{stdout}");
    assert!(
        !stdout.chars().any(|c| matches!(c, '\u{2028}' | '\u{2029}')),
        "a line separator was displayed: {stdout:?}"
    );
    assert!(
        stderr.contains("summary contains a control character"),
        "{stderr}"
    );

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["description", "--bay", "fix-retry"],
    ));
    assert!(stdout.contains("one"), "{stdout}");
    assert!(
        stderr.contains("summary contains a control character"),
        "{stderr}"
    );
}

#[test]
fn readers_do_not_create_a_lock_file_on_a_lockless_bay() {
    let directory = TempDir::new().expect("temp dir");
    let live = workbays_root(directory.path()).join("fix-retry");
    fs::create_dir_all(&live).expect("creates the bay directory");
    fs::write(
        live.join("workbay.json"),
        serde_json::json!({
            "version": 1,
            "created_at": "2026-11-16T05:12:34Z",
            "summary": "Lockless summary",
            "description": "Lockless description",
        })
        .to_string(),
    )
    .expect("writes the manifest");
    let archived = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    assert!(!live.join(".workbay.lock").exists());
    assert!(!archived.join(".workbay.lock").exists());

    success(&run_in(directory.path(), &["list"]));
    success(&run_in(directory.path(), &["list", "--json"]));
    success(&run_in(directory.path(), &["list", "--archived"]));
    success(&run_in(directory.path(), &["list", "--archived", "--json"]));
    success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    success(&run_in(
        directory.path(),
        &["summary", "--bay", "fix-retry"],
    ));
    success(&run_in(
        directory.path(),
        &["description", "--bay", "fix-retry"],
    ));
    success(&run_in(directory.path(), &["prune", "--dry-run"]));

    assert!(
        !live.join(".workbay.lock").exists(),
        "a reader created a lock file in the live bay"
    );
    assert!(
        !archived.join(".workbay.lock").exists(),
        "a reader created a lock file in the archived bay"
    );
}
