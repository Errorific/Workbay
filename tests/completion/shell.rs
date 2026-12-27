use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use tempfile::TempDir;

use crate::support::*;

#[test]
fn shell_init_prints_the_integration() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let script = success(&run_in(directory.path(), &["shell", "init", "zsh"]));

    // The wrapper, which is what lets a command change directory.
    assert!(script.contains("bay() {"));
    assert!(script.contains("BAY_DIRECTIVE_FILE=\"$directive\""));
    assert!(script.contains("builtin cd -- \"$(<\"$directive\")\""));

    // clap's registration, bound to the wrapper's name.
    assert!(script.contains("function _clap_dynamic_completer_bay()"));
    assert!(script.contains("compdef _clap_dynamic_completer_bay bay"));

    // The line to put in the startup file, and the completion system it needs.
    assert!(script.contains(
        "if command -v bay >/dev/null 2>&1; then eval \"$(command bay shell init zsh)\"; fi"
    ));
    assert!(script.contains("autoload -Uz compinit && compinit"));
}

#[test]
fn shell_init_help_names_the_line_the_startup_file_holds() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let help = success(&run_in(directory.path(), &["shell", "init", "--help"]));

    assert!(help.contains(
        "if command -v bay >/dev/null 2>&1; then eval \"$(command bay shell init zsh)\"; fi"
    ));
}

#[test]
fn shell_init_rejects_a_shell_it_does_not_support() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let output = run_in(directory.path(), &["shell", "init", "bash"]);

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        reported.contains("[possible values: zsh]"),
        "expected the supported shells to be reported: {reported}"
    );
}

#[test]
fn cd_writes_the_bay_directory_for_the_shell() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    let directive = directory.path().join("directive");
    fs::write(&directive, "").expect("creates the file the wrapper makes");

    let output = bay_command(directory.path())
        .env("BAY_DIRECTIVE_FILE", &directive)
        .args(["cd", "alpha"])
        .output()
        .expect("failed to run bay");

    // `cd` says nothing on stdout: the shell moving is the report, and stdout
    // stays the contract it is for every other command.
    assert!(
        success(&output).is_empty(),
        "cd printed to the command's output"
    );
    assert_eq!(
        PathBuf::from(fs::read_to_string(&directive).expect("reads the directive")),
        workbays_root(directory.path()).join("alpha")
    );
}

#[test]
fn cd_without_the_shell_integration_reports_it() {
    let directory = TempDir::new().expect("creates a temporary directory");

    // No bay is created, so the report proves the missing integration is decided
    // before the bay is resolved: a shell that cannot move has no use for a
    // configuration error or a bay that is not there.
    let output = bay_command(directory.path())
        .args(["cd", "alpha"])
        .output()
        .expect("failed to run bay");

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    assert!(
        output.stdout.is_empty(),
        "cd printed to the command's output"
    );
    let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        reported.contains("no shell to move: BAY_DIRECTIVE_FILE is unset or names no usable file"),
        "expected the missing integration to be reported: {reported}"
    );
    assert!(
        reported.contains("bay shell init zsh"),
        "expected the install line to be named: {reported}"
    );
}

#[test]
fn cd_reports_a_variable_that_names_no_directive_file() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let missing = directory.path().join("missing");

    // The wrapper creates the file before it runs the command, so a variable
    // that names nothing means no wrapper is listening for this run, whatever
    // set the variable.
    for value in [String::new(), missing.display().to_string()] {
        let output = bay_command(directory.path())
            .env("BAY_DIRECTIVE_FILE", &value)
            .args(["cd", "alpha"])
            .output()
            .expect("failed to run bay");

        assert!(
            !output.status.success(),
            "bay succeeded with {value:?} as the directive"
        );
        let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
        assert!(
            reported.contains("no shell to move"),
            "expected {value:?} to report no shell to move: {reported}"
        );
    }

    assert!(!missing.exists(), "cd created the directive file");
}

#[test]
fn cd_validates_the_slug_before_the_shell() {
    let directory = TempDir::new().expect("creates a temporary directory");

    let output = bay_command(directory.path())
        .args(["cd", "../elsewhere"])
        .output()
        .expect("failed to run bay");

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        reported.contains("invalid slug"),
        "expected the slug to be reported: {reported}"
    );
}

#[test]
fn cd_of_a_bay_that_is_not_there_writes_no_directive() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let directive = directory.path().join("directive");
    fs::write(&directive, "").expect("creates the file the wrapper makes");

    let output = bay_command(directory.path())
        .env("BAY_DIRECTIVE_FILE", &directive)
        .args(["cd", "missing"])
        .output()
        .expect("failed to run bay");

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        reported.contains("no bay at"),
        "expected the missing bay to be reported: {reported}"
    );
    assert_eq!(
        fs::read_to_string(&directive).expect("reads the directive"),
        "",
        "a failed cd asked the shell to move"
    );
}

#[test]
fn cd_reports_a_directive_file_it_cannot_write() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    let directive = directory.path().join("directive");
    fs::write(&directive, "").expect("creates the file the wrapper makes");
    fs::set_permissions(&directive, fs::Permissions::from_mode(0o444))
        .expect("makes the file read-only");

    // A process that bypasses the permission, which includes root, would see the
    // write succeed, so the test would fail for a reason unrelated to bay.
    if fs::OpenOptions::new().write(true).open(&directive).is_ok() {
        eprintln!("skipping: this process can write a read-only file");
        return;
    }

    let output = bay_command(directory.path())
        .env("BAY_DIRECTIVE_FILE", &directive)
        .args(["cd", "alpha"])
        .output()
        .expect("failed to run bay");

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    assert!(
        output.stdout.is_empty(),
        "cd printed to the command's output"
    );
    let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        reported.contains(&format!(
            "writing the shell directive {}",
            directive.display()
        )),
        "expected the write failure to be reported: {reported}"
    );
}

#[test]
fn cd_takes_no_json_record() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    // A command that only works inside the shell integration has no consumer
    // for a record, so it accepts none and stdout stays empty.
    let output = run_in(directory.path(), &["cd", "alpha", "--json"]);

    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let reported = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        reported.contains("unexpected argument '--json'"),
        "expected --json to be refused: {reported}"
    );
}
