use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

use tempfile::TempDir;

/// A `bay` command with its configuration, home, and locale isolated.
fn bay_command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bay"));
    command
        .env("XDG_CONFIG_HOME", directory)
        .env("HOME", directory)
        .env("LC_ALL", "C");
    command
}

/// Runs `bay` with its configuration and home directory pointed at
/// `directory`, so no test can read or write the real user configuration, home
/// directory, or workbays.
fn run_in(directory: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

/// Runs `bay` with its configuration and home directory pointed at
/// `directory`, inside `working`, so a command that targets a bay by the
/// working directory sees the one the test intends.
fn run_from(directory: &Path, working: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .current_dir(working)
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

/// Runs `bay` with an absolute `XDG_CONFIG_HOME` and no home directory,
/// inside `directory`, so a path that is wrongly treated as relative is
/// visible.
fn run_without_home(directory: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .current_dir(directory)
        .env_remove("HOME")
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

fn config_path(directory: &Path) -> PathBuf {
    directory.join("workbay").join("config.toml")
}

fn workbays_root(directory: &Path) -> PathBuf {
    directory.join("workbays")
}

fn write_config(directory: &Path, text: &str) {
    let path = config_path(directory);
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(path, text).expect("writes file");
}

/// A git command isolated from the user's configuration and identity.
fn git_command(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", directory.join(".gitconfig-unused"))
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("LC_ALL", "C");
    command
}

/// Runs `git` in `directory` with a configuration isolated from the user's, so
/// a test does not depend on global git settings.
fn git_in(directory: &Path, arguments: &[&str]) {
    let output = git_command(directory)
        .args(arguments)
        .output()
        .expect("failed to run git");

    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Creates a repository with one commit, for a clone to read.
fn create_repo(path: &Path) {
    create_repo_on(path, "main");
}

/// Creates a repository with one commit on `branch`, for a clone to read.
fn create_repo_on(path: &Path, branch: &str) {
    fs::create_dir_all(path).expect("creates the repository directory");
    let initial_branch = format!("--initial-branch={branch}");
    git_in(path, &["init", &initial_branch]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    git_in(path, &["add", "README.md"]);
    git_in(path, &["commit", "-m", "initial"]);
}

/// Runs `git` in `directory` with the same isolation as [`git_in`] and returns
/// its standard output.
fn git_stdout(directory: &Path, arguments: &[&str]) -> String {
    let output = git_command(directory)
        .args(arguments)
        .output()
        .expect("failed to run git");

    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).expect("stdout is UTF-8")
}

/// Points `url` at `source` in a git configuration file that `bay` will read,
/// so a clone reads a repository on disk rather than the network.
fn rewrite_url(directory: &Path, url: &str, source: &Path) -> PathBuf {
    let path = directory.join("gitconfig");
    fs::write(
        &path,
        format!("[url \"{}\"]\n\tinsteadOf = {url}\n", source.display()),
    )
    .expect("writes the git configuration");

    path
}

/// Runs `bay` with git's global configuration replaced by `git_config`.
fn run_with_git_config(
    directory: &Path,
    working: &Path,
    git_config: &Path,
    arguments: &[&str],
) -> Output {
    bay_command(directory)
        .current_dir(working)
        .env("GIT_CONFIG_GLOBAL", git_config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

fn success(output: &Output) -> String {
    assert!(
        output.status.success(),
        "bay failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).expect("stdout is not UTF-8")
}

fn failure(output: &Output) -> String {
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8")
}

/// Asserts the command succeeded and returns its stdout and stderr.
///
/// `bay status` warns on stderr until the safety scan lands, so its tests
/// cannot use [`success`], which requires an empty stderr.
fn success_reporting(output: &Output) -> (String, String) {
    assert!(
        output.status.success(),
        "bay failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    (
        String::from_utf8(output.stdout.clone()).expect("stdout is not UTF-8"),
        String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8"),
    )
}

/// The warning `bay status` prints while the safety scan is missing.
const STATUS_WARNING: &str = "warning: bay status does not yet check the bay's projects, so uncommitted, stashed, and unpushed work is not reported\n";

/// The warning `bay close` prints while the safety scan is missing.
const CLOSE_WARNING: &str = "warning: bay close does not yet check the bay's projects; the bay was archived without checking for uncommitted, stashed, or unpushed work\n";

/// The warning `bay close` prints when it leaves the caller in the archive.
const CLOSE_LEFT_BEHIND_WARNING: &str = "warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it\n";

/// Reads a string field from the manifest a bay was created with.
fn manifest_field(bay: &Path, field: &str) -> String {
    let text = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parses the manifest");

    value[field].as_str().expect("a string field").to_owned()
}

/// Every entry below `directory`, with its size and modification time.
///
/// A command that changes nothing leaves this unchanged, which is how a test
/// can tell that `bay status` writes nothing rather than assuming it.
fn snapshot(directory: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut entries = Vec::new();
    let mut pending = vec![directory.to_path_buf()];

    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path).expect("reads metadata");
        entries.push((
            path.clone(),
            metadata.len(),
            metadata.modified().expect("a modification time"),
        ));

        if metadata.is_dir() {
            for entry in fs::read_dir(&path).expect("reads the directory") {
                pending.push(entry.expect("an entry").path());
            }
        }
    }

    entries.sort();
    entries
}

#[test]
fn version_prints_name_and_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .arg("--version")
        .output()
        .expect("failed to run bay");

    assert_eq!(
        success(&output),
        format!("bay {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn config_show_reports_an_absent_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "show"]));

    assert_eq!(
        stdout,
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root: {}\n",
            path.display(),
            workbays_root(directory.path()).display()
        )
    );
    assert!(!path.exists(), "reading created the config file");
}

#[test]
fn config_show_reports_the_resolved_file_as_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": config_path(directory.path()),
            "present": false,
            "config": {
                "workbays_root": workbays_root(directory.path()),
            },
        })
    );
}

#[test]
fn config_show_reports_a_present_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    success(&run_in(directory.path(), &["config", "init"]));

    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert_eq!(
        stdout,
        format!(
            "config file: {}\nworkbays_root: {}\n",
            path.display(),
            workbays_root(directory.path()).display()
        )
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": path,
            "present": true,
            "config": {
                "workbays_root": workbays_root(directory.path()),
            },
        })
    );
}

#[test]
fn config_show_reports_a_configured_root() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "workbays_root = \"/mnt/workbays\"\n");

    let stdout = success(&run_in(directory.path(), &["config", "show"]));

    assert!(
        stdout.ends_with("workbays_root: /mnt/workbays\n"),
        "unexpected stdout: {stdout}"
    );
}

#[test]
fn config_show_without_home_reports_the_default_root_unexpanded() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_without_home(directory.path(), &["config", "show"]));

    assert_eq!(
        stdout,
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root: ~/workbays (unexpanded: HOME is not set to an absolute path)\n",
            path.display()
        )
    );

    let stdout = success(&run_without_home(
        directory.path(),
        &["config", "show", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": path,
            "present": false,
            "config": {
                "workbays_root": "~/workbays",
            },
        })
    );
}

#[test]
fn config_show_falls_back_to_the_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env("HOME", directory.path())
        .args(["config", "show"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        success(&output),
        format!(
            "config file: {} (not found, using defaults)\nworkbays_root: {}\n",
            directory
                .path()
                .join(".config")
                .join("workbay")
                .join("config.toml")
                .display(),
            workbays_root(directory.path()).display()
        )
    );
}

#[test]
fn config_show_fails_without_a_configuration_directory() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("HOME")
        .args(["config", "show"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        failure(&output),
        "bay: cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME\n"
    );
}

#[test]
fn config_show_ignores_a_relative_home() {
    let output = Command::new(env!("CARGO_BIN_EXE_bay"))
        .env_remove("XDG_CONFIG_HOME")
        .env("HOME", ".")
        .args(["config", "show"])
        .output()
        .expect("failed to run bay");

    assert_eq!(
        failure(&output),
        "bay: cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME\n"
    );
}

#[test]
fn config_init_reports_the_created_path_as_json() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "init", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value, serde_json::json!({ "path": path }));
    assert!(path.exists());
}

#[test]
fn config_init_seeds_a_usable_file() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    let stdout = success(&run_in(directory.path(), &["config", "init"]));
    assert_eq!(stdout, format!("created {}\n", path.display()));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.starts_with("# Workbay user configuration.\n"),
        "unexpected seeded content: {seeded}"
    );

    // The seeded file must load: show reports it as present without complaint.
    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert!(
        stdout.starts_with(&format!("config file: {}\n", path.display())),
        "unexpected stdout: {stdout}"
    );
}

#[test]
fn config_init_refuses_to_overwrite() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    success(&run_in(directory.path(), &["config", "init"]));

    let stderr = failure(&run_in(directory.path(), &["config", "init"]));

    assert_eq!(
        stderr,
        format!("bay: config file {} already exists\n", path.display())
    );
}

#[test]
fn config_show_names_the_file_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(&path, "this is not toml\n").expect("writes file");

    let stderr = failure(&run_in(directory.path(), &["config", "show"]));

    // A parse error carries the TOML source location, so it spans several
    // lines. The path is on the first one and the rest is the snippet, whose
    // wording and layout come from the pinned TOML parser rather than from
    // bay. Expect this assertion to break on a parser upgrade, and to be
    // correct once the expected text is updated.
    assert_eq!(
        stderr,
        format!(
            "bay: parsing config file {}: TOML parse error at line 1, column 6\n  |\n1 | this is not toml\n  |      ^\nkey with no value, expected `=`\n\n",
            path.display()
        )
    );
}

#[test]
fn create_writes_the_bay_and_its_manifest() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["create", "fix-retry"]));

    assert_eq!(stdout, "✓ Created bay fix-retry at ~/workbays/fix-retry\n");

    let bay = workbays_root(directory.path()).join("fix-retry");
    assert!(bay.is_dir(), "the bay directory was not created");
    let text = fs::read_to_string(bay.join("workbay.json")).expect("the manifest was not created");
    let manifest: serde_json::Value =
        serde_json::from_str(&text).expect("the manifest is not JSON");

    assert_eq!(manifest["version"], serde_json::json!(1));
    assert!(
        manifest.get("slug").is_none(),
        "the manifest stored the bay's name: {manifest}"
    );
    assert!(manifest.get("archived_at").is_none());
    let created_at = manifest["created_at"]
        .as_str()
        .expect("created_at is a string");
    let parsed: jiff::Timestamp = created_at.parse().expect("created_at is a timestamp");
    assert_eq!(
        parsed.to_string(),
        created_at,
        "created_at is not canonical"
    );
    assert!(
        !bay.join(".workbay.json.tmp").exists(),
        "a temporary manifest was left behind"
    );
}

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
fn add_clones_a_repository_into_the_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo(&source);
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");

    let stdout = success(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo\n"
    );
    assert_eq!(
        fs::read_to_string(bay.join("repo").join("README.md")).expect("reads"),
        "readme\n"
    );
    assert!(
        bay.join("repo").join(".git").is_dir(),
        "the project is not a full clone"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/repo.git",
        "the clone did not keep the URL it was given as origin"
    );
    assert_eq!(
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        manifest,
        "adding a project changed the manifest"
    );
}

#[test]
fn add_checks_out_the_remotes_default_branch() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo_on(&source, "trunk");
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let bay = workbays_root(directory.path()).join("fix-retry");

    success(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay.join("repo"), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "trunk"
    );
}

#[test]
fn add_prints_the_project_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo(&source);
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stdout = success(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &[
            "add",
            "https://example.invalid/repo.git",
            "fix-retry",
            "--json",
        ],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay.join("repo"),
            "name": "repo",
            "url": "https://example.invalid/repo.git",
        })
    );
}

#[test]
fn add_targets_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo(&source);
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stdout = success(&run_with_git_config(
        directory.path(),
        &bay,
        &git_config,
        &["add", "https://example.invalid/repo.git"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo\n"
    );
    assert!(bay.join("repo").join("README.md").is_file());
}

#[test]
fn add_refuses_an_existing_project_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::create_dir_all(bay.join("repo")).expect("creates the occupied directory");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot add a project to {}: it already exists; if an earlier add was interrupted, remove the leftover and retry\n",
            bay.join("repo").display()
        )
    );
    assert!(
        bay.join("repo").is_dir(),
        "a refused add changed the existing directory"
    );
}

#[test]
fn add_refuses_a_file_where_the_project_belongs() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("repo"), "not a project").expect("writes a file");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot add a project to {}: it already exists; if an earlier add was interrupted, remove the leftover and retry\n",
            bay.join("repo").display()
        )
    );
    assert_eq!(
        fs::read_to_string(bay.join("repo")).expect("reads"),
        "not a project"
    );
}

#[test]
fn add_removes_the_directory_when_the_clone_fails() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let missing = directory.path().join("missing");
    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &missing,
    );
    let destination = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let stderr = failure(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert!(
        stderr.starts_with(&format!(
            "bay: cloning https://example.invalid/repo.git into {}: ",
            destination.display()
        )),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("does not appear to be a git repository"),
        "git's explanation is missing: {stderr}"
    );
    assert!(
        !stderr.contains("Cloning into"),
        "git's progress line was reported as the failure: {stderr}"
    );
    assert!(
        !destination.exists(),
        "the failed clone left a directory behind"
    );
}

#[test]
fn add_removes_a_clone_that_failed_after_writing_files() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let source = directory.path().join("source");
    create_repo(&source);

    // A tree entry longer than the filesystem allows lets the clone write its
    // git data and then fail during checkout, leaving a populated directory for
    // the cleanup to remove.
    let blob_file = directory.path().join("blob");
    fs::write(&blob_file, "x").expect("writes a blob");
    let blob_file = blob_file.to_str().expect("the path is UTF-8").to_owned();
    let blob = git_stdout(&source, &["hash-object", "-w", &blob_file])
        .trim()
        .to_owned();
    let long_name = "a".repeat(300);
    let cacheinfo = format!("100644,{blob},{long_name}");
    git_in(
        &source,
        &["update-index", "--add", "--cacheinfo", &cacheinfo],
    );
    let tree = git_stdout(&source, &["write-tree"]).trim().to_owned();
    let commit = git_stdout(&source, &["commit-tree", &tree, "-m", "long path"])
        .trim()
        .to_owned();
    git_in(&source, &["update-ref", "refs/heads/main", &commit]);

    let git_config = rewrite_url(
        directory.path(),
        "https://example.invalid/repo.git",
        &source,
    );
    let destination = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let stderr = failure(&run_with_git_config(
        directory.path(),
        directory.path(),
        &git_config,
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert!(
        stderr.contains("unable to checkout working tree"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !stderr.contains("Cloning into"),
        "git's progress line was reported as the failure: {stderr}"
    );
    assert!(
        !stderr.contains("You can inspect what was checked out"),
        "git's checkout instructions reached the user after the clone was removed: {stderr}"
    );
    assert!(
        stderr.contains("the directory was removed"),
        "the error did not say the directory was removed: {stderr}"
    );
    assert!(
        !destination.exists(),
        "the failed clone left its files behind"
    );
}

#[test]
fn add_rejects_urls_bay_cannot_clone() {
    let directory = TempDir::new().expect("temp dir");

    for url in [
        "git://example.invalid/repo.git",
        "http://example.invalid/repo.git",
    ] {
        let stderr = failure(&run_in(directory.path(), &["add", url, "fix-retry"]));

        assert_eq!(
            stderr,
            format!(
                "bay: invalid repository URL \"{url}\": use an https:// or ssh:// URL, or the user@host:path form\n"
            )
        );
    }

    assert!(
        !workbays_root(directory.path()).exists(),
        "a rejected URL created the workbays directory"
    );
}

#[test]
fn add_rejects_a_repository_name_that_cannot_be_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let url = "https://example.invalid/.hidden";

    let stderr = failure(&run_in(directory.path(), &["add", url, "fix-retry"]));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot add a project from \"{url}\": the repository name \".hidden\" cannot be used as a directory name\n"
        )
    );
    assert!(
        !workbays_root(directory.path()).exists(),
        "a rejected repository name created the workbays directory"
    );
}

#[test]
fn add_rejects_a_transport_that_runs_a_command() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(directory.path(), &["add", "ext::sh", "fix-retry"]));

    assert_eq!(
        stderr,
        "bay: invalid repository URL \"ext::sh\": use an https:// or ssh:// URL, or the user@host:path form\n"
    );
}

#[test]
fn add_rejects_an_invalid_slug() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "https://example.invalid/repo.git", "Fix-Retry"],
    ));

    assert!(
        stderr.starts_with("bay: invalid slug \"Fix-Retry\":"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn add_fails_for_a_bay_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!("bay: no bay at {}\n", root.join("fix-retry").display())
    );
}

#[test]
fn add_fails_without_a_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(
        directory.path(),
        &["add", "https://example.invalid/repo.git", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: workbays_root uses ~ but HOME is not set to an absolute path\n"
    );
}

#[test]
fn status_reports_a_bay_named_on_the_command_line() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    // The working directory is outside the workbays root, so only the slug can
    // name the bay.
    let (stdout, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
    assert_eq!(stderr, STATUS_WARNING);
}

#[test]
fn status_reports_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let (stdout, stderr) = success_reporting(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
    assert_eq!(stderr, STATUS_WARNING);
}

#[test]
fn status_reports_the_bay_from_a_directory_inside_one_of_its_projects() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let nested = workbays_root(directory.path())
        .join("fix-retry")
        .join("project-x")
        .join("src");
    fs::create_dir_all(&nested).expect("creates the nested directory");
    let created_at = manifest_field(
        &workbays_root(directory.path()).join("fix-retry"),
        "created_at",
    );

    let (stdout, _) = success_reporting(&run_from(directory.path(), &nested, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn status_reports_a_bay_renamed_by_hand_under_its_directory_name() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let root = workbays_root(directory.path());
    let renamed = root.join("fix-retry-two");
    fs::rename(root.join("fix-retry"), &renamed).expect("renames the bay");
    let created_at = manifest_field(&renamed, "created_at");

    let (stdout, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry-two"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry-two at ~/workbays/fix-retry-two, created {created_at}\n")
    );
    assert_eq!(stderr, STATUS_WARNING);
}

#[test]
fn status_and_close_follow_a_directory_name_that_is_not_a_slug() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let root = workbays_root(directory.path());
    let renamed = root.join("My Bay");
    fs::rename(root.join("fix-retry"), &renamed).expect("renames the bay");
    let created_at = manifest_field(&renamed, "created_at");

    // The name is outside the slug grammar, so only the working directory can
    // name this bay.
    let (stdout, stderr) =
        success_reporting(&run_from(directory.path(), &renamed, &["status", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": &renamed,
            "version": 1,
            "slug": "My Bay",
            "created_at": &created_at,
        })
    );
    assert_eq!(stderr, STATUS_WARNING);

    let (stdout, stderr) =
        success_reporting(&run_from(directory.path(), &renamed, &["close", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    let archived = only_archived(directory.path());
    let archived_at = manifest_field(&archived, "archived_at");
    assert_eq!(
        archived.file_name().expect("a name"),
        format!("{}-My Bay", archive_stamp(&archived_at)).as_str()
    );
    assert_eq!(
        value,
        serde_json::json!({
            "path": &archived,
            "version": 1,
            "slug": "My Bay",
            "created_at": &created_at,
            "archived_at": &archived_at,
        })
    );
    assert_eq!(
        stderr,
        format!("{CLOSE_LEFT_BEHIND_WARNING}{CLOSE_WARNING}")
    );
}

#[test]
fn status_prints_the_bay_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let (stdout, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry", "--json"],
    ));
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
    assert_eq!(
        stderr, STATUS_WARNING,
        "the warning must not go to stdout, where it would spoil the JSON"
    );
}

#[test]
fn status_fails_for_a_bay_that_is_not_there() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");
    let bay = root.join("fix-retry");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry"],
    ));

    assert_eq!(stderr, format!("bay: no bay at {}\n", bay.display()));
}

#[test]
fn status_names_a_missing_workbays_root() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    let bay = root.join("fix-retry");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: workbays root {} is not a directory\n",
            bay.display(),
            root.display()
        )
    );
}

#[test]
fn status_fails_for_a_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let unknown = workbays_root(directory.path()).join("notes");
    fs::create_dir_all(&unknown).expect("creates the directory");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "notes"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: the directory has no workbay.json manifest\n",
            unknown.display()
        )
    );
}

#[test]
fn status_fails_outside_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());

    let stderr = failure(&run_from(directory.path(), directory.path(), &["status"]));

    // The working directory comes from the operating system with symlinks
    // resolved, so the message names the resolved form of the temporary
    // directory on platforms where it differs.
    let from = fs::canonicalize(directory.path()).expect("resolves the directory");
    assert_eq!(
        stderr,
        format!(
            "bay: no bay contains {}: bays live directly in {}\n",
            from.display(),
            root.display()
        )
    );
}

#[test]
fn status_fails_from_the_workbays_root_itself() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::create_dir_all(&root).expect("creates the root");

    let stderr = failure(&run_from(directory.path(), &root, &["status"]));

    let from = fs::canonicalize(&root).expect("resolves the root");
    assert_eq!(
        stderr,
        format!(
            "bay: no bay contains {}: bays live directly in {}\n",
            from.display(),
            root.display()
        )
    );
}

#[test]
fn status_rejects_an_invalid_slug() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "Fix-Retry"],
    ));

    assert_eq!(
        stderr,
        "bay: invalid slug \"Fix-Retry\": use lowercase letters, digits and hyphens, starting and ending with a letter or digit, at most 64 characters\n"
    );
}

#[test]
fn status_names_the_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = bay.join("workbay.json");
    fs::write(&manifest, "not json").expect("writes a broken manifest");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry"],
    ));

    // The wording after the path comes from the pinned JSON parser rather than
    // from bay, so the assertion stops at the prefix that bay controls.
    assert!(
        stderr.starts_with(&format!("bay: parsing manifest {}: ", manifest.display())),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn status_warns_about_a_manifest_version_it_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    let manifest = bay.join("workbay.json");
    fs::write(
        &manifest,
        format!("{{\"version\": 2, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes a newer manifest");

    let (stdout, stderr) = success_reporting(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
    assert_eq!(
        stderr,
        format!(
            "warning: {} was written as manifest version 2; this version of bay understands version 1\n{STATUS_WARNING}",
            manifest.display()
        )
    );
}

#[test]
fn status_refuses_a_manifest_from_a_later_version() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = bay.join("workbay.json");
    fs::write(
        &manifest,
        "{\"version\": 2, \"started_at\": \"2026-11-16T05:12:34Z\"}",
    )
    .expect("writes a manifest this binary cannot read");

    let stderr = failure(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stderr,
        format!(
            "bay: manifest {} is version 2, and this version of bay reads up to version 1\n",
            manifest.display()
        )
    );
}

#[test]
fn status_reports_an_archived_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    let archived_at = "2026-11-20T01:02:03Z";
    fs::write(
        bay.join("workbay.json"),
        format!(
            "{{\"version\": 1, \"created_at\": \"{created_at}\", \"archived_at\": \"{archived_at}\"}}"
        ),
    )
    .expect("writes an archived manifest");

    let (stdout, _) = success_reporting(&run_from(directory.path(), &bay, &["status"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}, archived {archived_at}\n"
        )
    );

    let (stdout, _) = success_reporting(&run_from(directory.path(), &bay, &["status", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["archived_at"], serde_json::json!(archived_at));
}

#[cfg(unix)]
#[test]
fn status_fails_for_a_symbolic_link_in_the_root() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    let real = directory.path().join("elsewhere").join("fix-retry");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    fs::create_dir_all(real.parent().expect("has a parent")).expect("creates the directory");
    fs::rename(root.join("fix-retry"), &real).expect("moves the bay out of the root");
    let link = root.join("fix-retry");
    symlink(&real, &link).expect("links the bay");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["status", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no bay at {}: it is a symbolic link, and a bay is a real directory\n",
            link.display()
        )
    );
}

#[test]
fn status_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let before = snapshot(directory.path());

    success_reporting(&run_from(directory.path(), &bay, &["status"]));
    success_reporting(&run_from(directory.path(), &bay, &["status", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay status changed the working tree"
    );
}

#[test]
fn status_reports_an_invalid_slug_before_the_configuration() {
    let directory = TempDir::new().expect("temp dir");

    // With no usable HOME the configuration cannot be resolved either, so the
    // slug error proves which of the two is checked first.
    let stderr = failure(&run_without_home(
        directory.path(),
        &["status", "Fix-Retry"],
    ));

    assert!(
        stderr.starts_with("bay: invalid slug \"Fix-Retry\":"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn status_fails_without_a_home_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(
        directory.path(),
        &["status", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: workbays_root uses ~ but HOME is not set to an absolute path\n"
    );
}

/// The archive date as it appears in an archived bay's directory name: the
/// recorded timestamp with its punctuation removed.
fn archive_stamp(archived_at: &str) -> String {
    archived_at.replace(['-', ':'], "")
}

/// The one bay in the archive, which these tests close a single bay into.
fn only_archived(directory: &Path) -> PathBuf {
    let archive = workbays_root(directory).join(".archive");
    let mut entries: Vec<PathBuf> = fs::read_dir(&archive)
        .expect("reads the archive")
        .map(|entry| entry.expect("an entry").path())
        .collect();

    assert_eq!(entries.len(), 1, "unexpected archive contents: {entries:?}");
    entries.pop().expect("an entry")
}

#[test]
fn close_archives_the_bay_named_on_the_command_line() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("notes.md"), "scratch").expect("writes a file");

    let (stdout, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "fix-retry"],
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
    assert_eq!(stderr, CLOSE_WARNING);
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

    assert_eq!(
        stderr,
        format!("{CLOSE_LEFT_BEHIND_WARNING}{CLOSE_WARNING}")
    );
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

    let (stdout, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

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
        })
    );
    assert_eq!(
        stderr, CLOSE_WARNING,
        "the warning must not go to stdout, where it would spoil the JSON"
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
        &["close", "fix-retry", "--json"],
    ));
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("the warnings spoiled the JSON on stdout");

    assert_eq!(
        value["path"],
        serde_json::json!(only_archived(directory.path()))
    );
    assert_eq!(
        stderr,
        format!("{CLOSE_LEFT_BEHIND_WARNING}{CLOSE_WARNING}")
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
        &["close", "fix-retry"],
    ));

    let archived = only_archived(directory.path());
    assert_eq!(
        stderr,
        format!(
            "warning: {} was written as manifest version 2; this version of bay understands version 1\n{CLOSE_WARNING}",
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
fn close_forced_archives_the_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let (_, stderr) = success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "fix-retry", "--force"],
    ));

    assert_eq!(stderr, CLOSE_WARNING);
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
        &["close", "fix-retry"],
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
        &["close", "not-a-bay"],
    ));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "a failed close changed the working tree"
    );
}

#[test]
fn close_rejects_an_invalid_slug_before_the_configuration() {
    let directory = TempDir::new().expect("temp dir");

    // With no usable HOME the configuration cannot be resolved either, so the
    // slug error proves which of the two is checked first.
    let stderr = failure(&run_without_home(directory.path(), &["close", "Fix-Retry"]));

    assert!(
        stderr.starts_with("bay: invalid slug \"Fix-Retry\":"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn status_from_inside_the_archive_reports_the_archive() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success_reporting(&run_from(
        directory.path(),
        directory.path(),
        &["close", "fix-retry"],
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
