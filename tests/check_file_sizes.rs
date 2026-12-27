//! Tests for `scripts/check-file-sizes.sh`, which refuses production Rust files
//! over 500 code lines and test files over 1,000.
//!
//! Each test runs the script with a fake `tokei` on `PATH` that emits fixed
//! streaming output, so the script's parsing, path classification, limits, and
//! failure reporting are exercised without depending on the current tree.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The script under test.
fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check-file-sizes.sh")
}

/// The fake `tokei` that reads the rows written for one test.
const FAKE_TOKEI: &str = "#!/bin/sh
set -eu
if [ \"$*\" != \"--streaming simple --types Rust src tests\" ]; then
    printf 'unexpected tokei arguments: %s\\n' \"$*\" >&2
    exit 2
fi
cat \"$FAKE_TOKEI_OUTPUT\"
";

/// The two header lines `tokei --streaming simple` prints before its rows.
const HEADER: &str = "# language path lines code comments blanks\n################################################\n";

/// A tokei streaming simple row for a Rust file with the given counts.
fn row(path: &str, lines: u64, code: u64, comments: u64, blanks: u64) -> String {
    format!("      Rust {path} {lines} {code} {comments} {blanks}")
}

/// Runs the script with a fake `tokei` that reports `rows`.
fn check(rows: &[String]) -> Output {
    let directory = TempDir::new().expect("temp dir");
    let report = directory.path().join("tokei-output");
    let mut output = String::from(HEADER);
    for row in rows {
        output.push_str(row);
        output.push('\n');
    }
    fs::write(&report, output).expect("writes the fake tokei output");

    let bin = directory.path().join("bin");
    fs::create_dir_all(&bin).expect("creates the fake bin directory");
    let tokei = bin.join("tokei");
    fs::write(&tokei, FAKE_TOKEI).expect("writes the fake tokei");
    let mut permissions = fs::metadata(&tokei)
        .expect("reads the fake tokei metadata")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&tokei, permissions).expect("makes the fake tokei executable");

    let mut paths = vec![bin];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path = env::join_paths(paths).expect("builds PATH with the fake tokei");

    Command::new("sh")
        .arg(script())
        .env("PATH", path)
        .env("FAKE_TOKEI_OUTPUT", &report)
        .output()
        .expect("failed to run the file size check")
}

/// Asserts the script passed, quietly.
fn assert_passes(output: &Output) {
    assert!(
        output.status.success(),
        "the check failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "unexpected stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The script's stderr, which is where it reports failures.
fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8")
}

#[test]
fn files_at_their_code_line_limits_pass() {
    let output = check(&[
        row("src/prod.rs", 600, 500, 50, 50),
        row("src/bay/tests.rs", 1100, 1000, 50, 50),
        row("src/bay/tests/helper.rs", 1100, 1000, 50, 50),
        row("tests/cli/case.rs", 1100, 1000, 50, 50),
        row("tests/cli/with space.rs", 1100, 1000, 50, 50),
    ]);

    assert_passes(&output);
}

#[test]
fn a_production_file_over_the_limit_reports_all_line_counts() {
    let output = check(&[row("src/bay.rs", 600, 501, 30, 69)]);

    assert!(
        !output.status.success(),
        "the check unexpectedly passed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty(), "unexpected stdout");
    assert_eq!(
        stderr(&output),
        "error: src/bay.rs has 501 code lines, over the 500-line limit (600 total: 30 comments, 69 blanks)\nerror: 1 files exceed the code-line limits\n"
    );
}

#[test]
fn files_in_tests_directories_or_named_tests_rs_use_the_test_limit() {
    let output = check(&[
        row("tests/cli/case.rs", 1101, 1001, 50, 50),
        row("src/bay/tests.rs", 1101, 1001, 50, 50),
        row("src/bay/tests/helper.rs", 1101, 1001, 50, 50),
    ]);

    assert!(!output.status.success(), "the check unexpectedly passed");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    let stderr = stderr(&output);
    for path in [
        "tests/cli/case.rs",
        "src/bay/tests.rs",
        "src/bay/tests/helper.rs",
    ] {
        assert!(
            stderr.contains(&format!(
                "error: {path} has 1001 code lines, over the 1000-line limit "
            )),
            "the failure does not name {path} with the test limit: {stderr}"
        );
    }
    assert!(
        !stderr.contains("500-line limit"),
        "a test file was judged by the production limit: {stderr}"
    );
    assert!(stderr.ends_with("error: 3 files exceed the code-line limits\n"));
}

#[test]
fn tests_like_names_outside_the_classification_stay_production() {
    let output = check(&[
        row("src/bay/attests.rs", 510, 501, 5, 4),
        row("src/bay/tests_helper.rs", 510, 501, 5, 4),
        row("src/contests/case.rs", 510, 501, 5, 4),
    ]);

    assert!(!output.status.success(), "the check unexpectedly passed");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    let stderr = stderr(&output);
    for path in [
        "src/bay/attests.rs",
        "src/bay/tests_helper.rs",
        "src/contests/case.rs",
    ] {
        assert!(
            stderr.contains(&format!(
                "error: {path} has 501 code lines, over the 500-line limit "
            )),
            "the failure does not name {path} with the production limit: {stderr}"
        );
    }
    assert!(
        !stderr.contains("1000-line limit"),
        "a production file was judged by the test limit: {stderr}"
    );
    assert!(stderr.ends_with("error: 3 files exceed the code-line limits\n"));
}

#[test]
fn a_path_with_whitespace_is_reported_as_one_path() {
    let output = check(&[row("src/with space/file name.rs", 600, 501, 50, 49)]);

    assert!(!output.status.success(), "the check unexpectedly passed");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    assert_eq!(
        stderr(&output),
        "error: src/with space/file name.rs has 501 code lines, over the 500-line limit (600 total: 50 comments, 49 blanks)\nerror: 1 files exceed the code-line limits\n"
    );
}

#[test]
fn every_over_limit_file_is_reported_in_path_order() {
    let output = check(&[
        row("tests/cli/b.rs", 1101, 1001, 50, 50),
        row("src/a.rs", 601, 501, 50, 50),
        row("src/z.rs", 700, 600, 50, 50),
    ]);

    assert!(!output.status.success(), "the check unexpectedly passed");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    assert_eq!(
        stderr(&output),
        "error: src/a.rs has 501 code lines, over the 500-line limit (601 total: 50 comments, 50 blanks)\n\
         error: src/z.rs has 600 code lines, over the 500-line limit (700 total: 50 comments, 50 blanks)\n\
         error: tests/cli/b.rs has 1001 code lines, over the 1000-line limit (1101 total: 50 comments, 50 blanks)\n\
         error: 3 files exceed the code-line limits\n"
    );
}
