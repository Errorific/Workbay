use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::support::*;

fn write_script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(path, body).expect("writes script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("makes script runnable");
}

fn slow_upload_pack(directory: &Path) -> PathBuf {
    let script = directory.join("slow-upload-pack");
    write_script(&script, "#!/bin/sh\nsleep 1\nexec git-upload-pack \"$@\"\n");
    script
}

fn concurrent_upload_pack(directory: &Path) -> PathBuf {
    let script = directory.join("concurrent-upload-pack");
    let lock = directory.join("upload-pack.lock");
    let ready = directory.join("upload-pack.ready");
    write_script(
        &script,
        &format!(
            "#!/bin/sh\nif mkdir \"{}\" 2>/dev/null; then\n  i=0\n  while [ ! -e \"{}\" ] && [ \"$i\" -lt 300 ]; do\n    sleep 0.01\n    i=$((i + 1))\n  done\n  [ -e \"{}\" ] || exit 1\nelse\n  : > \"{}\"\nfi\nexec git-upload-pack \"$@\"\n",
            lock.display(),
            ready.display(),
            ready.display(),
            ready.display()
        ),
    );
    script
}

fn set_upload_pack(project: &Path, script: &Path) {
    git_in(
        project,
        &[
            "config",
            "remote.origin.uploadpack",
            script.to_str().expect("the path is UTF-8"),
        ],
    );
}

fn add_failing_project(directory: &Path, library: &Path, name: &str) {
    let missing = directory.join(format!("{name}-missing.git"));
    let project = library.join(name);
    create_repo_with_origin(&project, missing.to_str().expect("the path is UTF-8"));
}

fn write_library_settings(directory: &Path, libraries: &[&Path], settings: &str) {
    let mut text = format!(
        "workbays_root = \"{}\"\n{}",
        workbays_root(directory).display(),
        settings
    );
    for library in libraries {
        text.push_str(&format!(
            "\n[[project_library]]\npath = \"{}\"\n",
            library.display()
        ));
    }
    write_config(directory, &text);
}

#[test]
fn libraries_update_threads_flag_runs_more_projects_at_once_than_the_setting() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let alpha_remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let beta_remote = add_project_to_library(directory.path(), &library, "beta", "beta");
    let script = concurrent_upload_pack(directory.path());
    for (name, remote) in [("alpha", &alpha_remote), ("beta", &beta_remote)] {
        advance_remote(
            directory.path(),
            remote,
            &format!("{name}-pusher"),
            "remote.txt",
            "updated\n",
        );
        set_upload_pack(&library.join(name), &script);
    }
    write_library_settings(
        directory.path(),
        &[&library],
        "library_update_threads = 1\n",
    );

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--threads", "2"],
    ));

    assert_update_report(
        &stdout,
        &["✓ alpha updated (main)", "✓ beta updated (main)"],
        "2 projects: 2 updated",
    );
    for (name, remote) in [("alpha", &alpha_remote), ("beta", &beta_remote)] {
        assert_eq!(
            git_stdout(&library.join(name), &["rev-parse", "main"]),
            git_stdout(remote, &["rev-parse", "refs/heads/main"])
        );
    }
}

#[test]
fn libraries_update_threads_requires_a_positive_whole_number() {
    let directory = TempDir::new().expect("temp dir");

    for (argument, expected) in [
        ("--threads", "number of threads must be greater than zero"),
        ("--threads=-1", "not a whole number of threads"),
        ("--threads=two", "not a whole number of threads"),
    ] {
        let output = if argument == "--threads" {
            run_in(directory.path(), &["libraries", "update", "--threads", "0"])
        } else {
            run_in(directory.path(), &["libraries", "update", argument])
        };

        assert!(!output.status.success(), "bay unexpectedly succeeded");
        assert!(output.stdout.is_empty(), "unexpected stdout");
        let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
        assert!(
            stderr.contains(expected),
            "unexpected stderr for {argument}: {stderr}"
        );
    }
}

#[test]
fn libraries_update_aborts_at_the_default_threshold_and_finishes_in_flight_work() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    for name in ["a-fail", "b-fail", "c-fail", "d-fail"] {
        add_failing_project(directory.path(), &library, name);
    }
    let slow_remote = add_project_to_library(directory.path(), &library, "e-slow", "e-slow");
    advance_remote(
        directory.path(),
        &slow_remote,
        "e-slow-pusher",
        "remote.txt",
        "updated\n",
    );
    let slow = library.join("e-slow");
    set_upload_pack(&slow, &slow_upload_pack(directory.path()));
    let untouched_remote =
        add_project_to_library(directory.path(), &library, "f-untouched", "f-untouched");
    advance_remote(
        directory.path(),
        &untouched_remote,
        "f-untouched-pusher",
        "remote.txt",
        "updated\n",
    );
    let untouched = library.join("f-untouched");
    let untouched_before = git_stdout(&untouched, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let output = run_in(directory.path(), &["libraries", "update", "--threads", "2"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");

    assert_eq!(
        stderr,
        "bay: update aborted after 4 failures; 1 projects not attempted\n"
    );
    let mut lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.pop(), Some("5 projects: 1 updated, 4 failed"));
    assert_eq!(lines.len(), 5, "unexpected stdout: {stdout}");
    for name in ["a-fail", "b-fail", "c-fail", "d-fail"] {
        let prefix = format!("✗ {name} failed: ");
        let matching: Vec<&&str> = lines
            .iter()
            .filter(|line| line.starts_with(&prefix))
            .collect();
        assert_eq!(matching.len(), 1, "unexpected stdout for {name}: {stdout}");
    }
    assert_eq!(
        lines
            .iter()
            .filter(|line| **line == "✓ e-slow updated (main)")
            .count(),
        1,
        "unexpected stdout: {stdout}"
    );
    assert!(
        !stdout.contains("f-untouched"),
        "untouched project reported: {stdout}"
    );
    assert_eq!(
        git_stdout(&slow, &["rev-parse", "main"]),
        git_stdout(&slow_remote, &["rev-parse", "refs/heads/main"])
    );
    assert_eq!(
        git_stdout(&untouched, &["rev-parse", "main"]),
        untouched_before,
        "an untouched project was updated"
    );
}

fn assert_aborted_json(value: &serde_json::Value, library: &Path) {
    assert_eq!(value["projects"].as_array().map(Vec::len), Some(2));
    assert_eq!(value["projects"][0]["name"], "a-fail");
    assert_eq!(value["projects"][1]["name"], "b-fail");
    assert_eq!(value["projects"][0]["status"], "failed");
    assert_eq!(value["projects"][1]["status"], "failed");
    assert_eq!(value["failed_count"], serde_json::json!(2));
    assert_eq!(value["failed_projects"].as_array().map(Vec::len), Some(2));
    assert_eq!(value["failed_projects"][0]["name"], "a-fail");
    assert_eq!(
        value["failed_projects"][0]["path"],
        serde_json::json!(library.join("a-fail"))
    );
    assert!(
        value["failed_projects"][0]["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );
    assert_eq!(value["failed_projects"][1]["name"], "b-fail");
    assert_eq!(value["aborted"], serde_json::json!(true));
    assert_eq!(value["not_attempted"], serde_json::json!(1));
}

#[test]
fn libraries_update_json_reports_failures_and_abort_details() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_failing_project(directory.path(), &library, "a-fail");
    add_failing_project(directory.path(), &library, "b-fail");
    let ok_remote = add_project_to_library(directory.path(), &library, "c-ok", "c-ok");
    advance_remote(
        directory.path(),
        &ok_remote,
        "c-ok-pusher",
        "remote.txt",
        "updated\n",
    );
    let ok = library.join("c-ok");
    let ok_before = git_stdout(&ok, &["rev-parse", "main"]);
    write_library_settings(
        directory.path(),
        &[&library],
        "library_update_threads = 1\nlibrary_update_failure_threshold = 2\n",
    );

    let output = run_in(directory.path(), &["libraries", "update", "--json"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");

    assert_eq!(
        stderr,
        "bay: update aborted after 2 failures; 1 projects not attempted\n"
    );
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_aborted_json(&value, &library);
    assert_eq!(
        git_stdout(&ok, &["rev-parse", "main"]),
        ok_before,
        "the unattempted project was updated"
    );
}

#[test]
fn libraries_update_json_keeps_discovery_order_when_projects_finish_out_of_order() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let alpha_remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    advance_remote(
        directory.path(),
        &alpha_remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    set_upload_pack(&library.join("alpha"), &slow_upload_pack(directory.path()));
    add_failing_project(directory.path(), &library, "beta");
    add_project_to_library(directory.path(), &library, "gamma", "gamma");
    write_library_config(directory.path(), &[&library]);

    let output = run_in(directory.path(), &["libraries", "update", "--json"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 3 projects\n");

    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    let names: Vec<&str> = value["projects"]
        .as_array()
        .expect("projects is an array")
        .iter()
        .map(|project| project["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(names, ["alpha", "beta", "gamma"]);
    assert_eq!(value["projects"][0]["status"], "updated");
    assert_eq!(value["projects"][1]["status"], "failed");
    assert_eq!(value["projects"][2]["status"], "up_to_date");
    assert_eq!(value["failed_count"], serde_json::json!(1));
    assert_eq!(value["failed_projects"].as_array().map(Vec::len), Some(1));
    assert_eq!(value["failed_projects"][0]["name"], "beta");
    assert_eq!(value["aborted"], serde_json::json!(false));
    assert_eq!(value["not_attempted"], serde_json::json!(0));
}

#[test]
fn libraries_update_continue_on_failure_attempts_every_project() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_failing_project(directory.path(), &library, "a-fail");
    add_failing_project(directory.path(), &library, "b-fail");
    let ok_remote = add_project_to_library(directory.path(), &library, "c-ok", "c-ok");
    advance_remote(
        directory.path(),
        &ok_remote,
        "c-ok-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_settings(
        directory.path(),
        &[&library],
        "library_update_threads = 1\nlibrary_update_failure_threshold = 1\n",
    );

    let output = run_in(directory.path(), &["libraries", "update"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(
        stderr,
        "bay: update aborted after 1 failures; 2 projects not attempted\n"
    );

    let output = run_in(
        directory.path(),
        &["libraries", "update", "--continue-on-failure"],
    );
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");

    assert_eq!(stderr, "bay: update failed for 2 of 3 projects\n");
    let mut lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.pop(), Some("3 projects: 1 updated, 2 failed"));
    assert_eq!(lines.len(), 3, "unexpected stdout: {stdout}");
    assert!(lines.contains(&"✓ c-ok updated (main)"));
    for name in ["a-fail", "b-fail"] {
        let prefix = format!("✗ {name} failed: ");
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.starts_with(&prefix))
                .count(),
            1,
            "unexpected stdout for {name}: {stdout}"
        );
    }
    assert_eq!(
        git_stdout(&library.join("c-ok"), &["rev-parse", "main"]),
        git_stdout(&ok_remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_aborts_when_the_threshold_is_reached_after_all_projects_start() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_failing_project(directory.path(), &library, "a-fail");
    add_failing_project(directory.path(), &library, "b-fail");
    write_library_settings(
        directory.path(),
        &[&library],
        "library_update_threads = 2\nlibrary_update_failure_threshold = 2\n",
    );

    let output = run_in(directory.path(), &["libraries", "update"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");

    assert_eq!(
        stderr,
        "bay: update aborted after 2 failures; 0 projects not attempted\n"
    );
    let mut lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.pop(), Some("2 projects: 2 failed"));
    assert_eq!(lines.len(), 2, "unexpected stdout: {stdout}");
    for name in ["a-fail", "b-fail"] {
        let prefix = format!("✗ {name} failed: ");
        assert!(
            lines.iter().any(|line| line.starts_with(&prefix)),
            "unexpected stdout for {name}: {stdout}"
        );
    }
}
