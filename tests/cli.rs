use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

use tempfile::TempDir;
use workbay::agent;

/// A `bay` command with its configuration, home, and locale isolated, and no
/// directive file, so a run is never given one by the environment it inherits.
fn bay_command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bay"));
    command
        .env("XDG_CONFIG_HOME", directory)
        .env("HOME", directory)
        .env("LC_ALL", "C")
        .env_remove("BAY_DIRECTIVE_FILE");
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

/// The file the shell integration creates for a run, which is where a command
/// writes the directory it wants the shell to change into.
fn directive_file(directory: &Path) -> PathBuf {
    let path = directory.join("directive");
    fs::write(&path, "").expect("creates the file the wrapper makes");
    path
}

/// The directory a command wrote into the directive file.
fn directive_target(path: &Path) -> PathBuf {
    PathBuf::from(fs::read_to_string(path).expect("reads the directive"))
}

/// A git command isolated from the user's configuration and identity.
fn git_command(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command
        // Git can spawn a detached maintenance run after a commit, which races
        // tests that snapshot the repository.
        .args(["-c", "maintenance.auto=false"])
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

/// Creates a repository with one commit on `main` and an `origin` remote.
fn create_repo_with_origin(path: &Path, url: &str) {
    create_repo(path);
    git_in(path, &["remote", "add", "origin", url]);
}

/// Writes a configuration that puts bays under `directory` and searches
/// `libraries` for projects, in the order given.
fn write_library_config(directory: &Path, libraries: &[&Path]) {
    let mut text = format!(
        "workbays_root = \"{}\"\n",
        workbays_root(directory).display()
    );
    for library in libraries {
        text.push_str(&format!(
            "\n[[project_library]]\npath = \"{}\"\n",
            library.display()
        ));
    }
    write_config(directory, &text);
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
/// Used where a command reports something on stderr, such as a warning about
/// an added project's remote or a manifest from a later version.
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

/// The warning `bay close` prints when it leaves the caller in the archive.
const CLOSE_LEFT_BEHIND_WARNING: &str = "warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it\n";

/// The start of the warning `bay create` prints when it created the bay but the
/// shell did not move, for the bay these tests create.
const CREATE_NOT_MOVED_WARNING: &str = "warning: created bay fix-retry at ~/workbays/fix-retry, but the shell did not change directory: ";

/// The start of the warning `bay restore` prints when it restored the bay but
/// the shell did not move, for the bay these tests restore.
const RESTORE_NOT_MOVED_WARNING: &str = "warning: restored bay fix-retry to ~/workbays/fix-retry, but the shell did not change directory: ";

/// The warning `bay restore` prints when it renamed the archive entry the shell
/// was standing in and the shell did not follow it.
const RESTORE_LEFT_BEHIND_WARNING: &str = "warning: the working directory was inside the archived bay, so it no longer exists; run cd ~/workbays/fix-retry to follow it\n";

/// A JSON record with its creation time replaced.
///
/// Two creates of the same bay are a second apart or less, so their records are
/// the same text apart from the time, which the clock alone decides.
fn without_created_at(record: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(record).expect("stdout is not JSON");
    let created_at = value["created_at"]
        .as_str()
        .expect("created_at is a string");
    record.replace(created_at, "CREATED_AT")
}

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

/// Creates a bare repository whose default branch is `main`, for tests to push
/// to without a network.
fn create_bare_repo(path: &Path) {
    git_in(
        path.parent().expect("the repository has a parent"),
        &[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            path.file_name()
                .expect("the repository has a name")
                .to_str()
                .expect("the name is UTF-8"),
        ],
    );
}

/// Creates a project in the library under `directory`, with a bare repository
/// of its own as `origin`, and returns the bare repository.
fn add_project(directory: &Path, name: &str) -> PathBuf {
    let remote = directory.join(format!("{name}-remote.git"));
    create_bare_repo(&remote);

    let source = directory.join("src").join(name);
    create_repo_with_origin(&source, remote.to_str().expect("the path is UTF-8"));
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    remote
}

/// Creates a checkout in `library` with its own bare `origin`, returning the
/// bare repository. `remote_name` keeps repositories apart across libraries.
fn add_project_to_library(
    directory: &Path,
    library: &Path,
    name: &str,
    remote_name: &str,
) -> PathBuf {
    let remote = directory.join(format!("{remote_name}-remote.git"));
    create_bare_repo(&remote);

    let source = library.join(name);
    create_repo_with_origin(&source, remote.to_str().expect("the path is UTF-8"));
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    remote
}

/// Writes a file in `repository`, commits it there, and returns nothing.
fn commit_file(repository: &Path, file: &str, content: &str, message: &str) {
    fs::write(repository.join(file), content).expect("writes a file");
    git_in(repository, &["add", file]);
    git_in(repository, &["commit", "--quiet", "-m", message]);
}

/// Clones `remote` into a directory under `directory`.
fn clone_remote(directory: &Path, remote: &Path, name: &str) -> PathBuf {
    let clone = directory.join(name);
    git_in(
        directory,
        &[
            "clone",
            "--quiet",
            remote.to_str().expect("the path is UTF-8"),
            clone.to_str().expect("the path is UTF-8"),
        ],
    );
    clone
}

/// Adds a commit to `remote`'s `main` from a fresh clone, leaving any other
/// checkout of it behind.
fn advance_remote(directory: &Path, remote: &Path, clone_name: &str, file: &str, content: &str) {
    let clone = clone_remote(directory, remote, clone_name);
    commit_file(&clone, file, content, &format!("add {file}"));
    git_in(&clone, &["push", "--quiet", "origin", "main"]);
}

/// A bay holding one project whose `origin` is a bare repository on disk, so a
/// test can push and fetch without a network.
///
/// Returns the bay, the project's directory, and the bare repository.
fn bay_with_project(directory: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let remote = add_project(directory, "project-x");

    let library = directory.join("src");
    write_library_config(directory, &[&library]);
    success(&run_in(directory, &["create", "fix-retry"]));
    success(&run_in(
        directory,
        &["add", "project-x", "--bay", "fix-retry"],
    ));

    let bay = workbays_root(directory).join("fix-retry");
    let project = bay.join("project-x");
    (bay, project, remote)
}

/// Squash-merges `branch` from `project` into the remote's `main`, the way a
/// pull request does, leaving the branch itself on no remote.
fn squash_merge_upstream(directory: &Path, project: &Path, remote: &Path, branch: &str) {
    let message = format!("squash of {branch}");
    let other = directory.join("other");
    git_in(
        directory,
        &[
            "clone",
            "--quiet",
            remote.to_str().expect("the path is UTF-8"),
            "other",
        ],
    );

    git_in(
        &other,
        &[
            "fetch",
            "--quiet",
            project.to_str().expect("the path is UTF-8"),
            branch,
        ],
    );
    git_in(&other, &["merge", "--squash", "FETCH_HEAD"]);
    git_in(&other, &["commit", "--quiet", "-m", &message]);
    git_in(&other, &["push", "--quiet", "origin", "main"]);

    // Containment is judged against what this bay last fetched.
    git_in(project, &["fetch", "--quiet", "origin"]);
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
            "config file: {} (not found, using defaults)\nworkbays_root (default): {}\narchive_retention_days (default): 30\nproject_library (default): (none)\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            path.display(),
            workbays_root(directory.path()).display(),
            directory.path().display()
        )
    );
    assert!(!path.exists(), "reading created the config file");
}

#[test]
fn config_show_reports_the_installed_skill_check() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = false\n");

    let stdout = success(&run_in(directory.path(), &["config", "show"]));
    assert!(
        stdout.ends_with("\ncheck_installed_skills (set): false\n"),
        "unexpected stdout: {stdout}"
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["set"], serde_json::json!(["check_installed_skills"]));
    assert_eq!(
        value["config"]["check_installed_skills"],
        serde_json::json!(false)
    );
}

#[test]
fn config_init_documents_the_installed_skill_check() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    success(&run_in(directory.path(), &["config", "init"]));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.contains("# check_installed_skills = false\n"),
        "unexpected seeded content: {seeded}"
    );
    assert!(
        seeded.contains("bay skills list, status, get, install, update, and remove"),
        "the seeded file does not say what the setting does not govern: {seeded}"
    );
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
            "set": [],
            "config": {
                "workbays_root": workbays_root(directory.path()),
                "archive_retention_days": 30,
                "project_library": [],
                "cd_after_create": false,
                "cd_after_restore": false,
                "cd_after_close": true,
                "cd_after_close_target": directory.path(),
                "check_installed_skills": true,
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
            "config file: {}\nworkbays_root (default): {}\narchive_retention_days (default): 30\nproject_library (default): (none)\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            path.display(),
            workbays_root(directory.path()).display(),
            directory.path().display()
        )
    );

    let stdout = success(&run_in(directory.path(), &["config", "show", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": path,
            "present": true,
            "set": [],
            "config": {
                "workbays_root": workbays_root(directory.path()),
                "archive_retention_days": 30,
                "project_library": [],
                "cd_after_create": false,
                "cd_after_restore": false,
                "cd_after_close": true,
                "cd_after_close_target": directory.path(),
                "check_installed_skills": true,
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
        stdout.ends_with(&format!(
            "workbays_root (set): /mnt/workbays\narchive_retention_days (default): 30\nproject_library (default): (none)\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            directory.path().display()
        )),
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
            "config file: {} (not found, using defaults)\nworkbays_root (default): ~/workbays (unexpanded: HOME is not set to an absolute path)\narchive_retention_days (default): 30\nproject_library (default): (none)\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): ~ (unexpanded: HOME is not set to an absolute path)\ncheck_installed_skills (default): true\n",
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
            "set": [],
            "config": {
                "workbays_root": "~/workbays",
                "archive_retention_days": 30,
                "project_library": [],
                "cd_after_create": false,
                "cd_after_restore": false,
                "cd_after_close": true,
                "cd_after_close_target": "~",
                "check_installed_skills": true,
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
            "config file: {} (not found, using defaults)\nworkbays_root (default): {}\narchive_retention_days (default): 30\nproject_library (default): (none)\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): {}\ncheck_installed_skills (default): true\n",
            directory
                .path()
                .join(".config")
                .join("workbay")
                .join("config.toml")
                .display(),
            workbays_root(directory.path()).display(),
            directory.path().display()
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
fn list_reports_no_bays_before_the_root_exists() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["list"]));

    assert_eq!(stdout, "No bays in ~/workbays\n");
    assert!(!workbays_root(directory.path()).exists());
}

#[test]
fn list_reports_no_archived_bays_before_the_archive_exists() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["list", "--archived"]));

    assert_eq!(stdout, "No archived bays in ~/workbays/.archive\n");
    assert!(!workbays_root(directory.path()).join(".archive").exists());
}

#[test]
fn list_fails_when_the_root_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let root = workbays_root(directory.path());
    fs::write(&root, "not a directory").expect("writes a file");

    let stderr = failure(&run_in(directory.path(), &["list"]));

    assert!(
        stderr.starts_with(&format!("bay: reading {}", root.display())),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_prints_the_bays_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "zebra"]));
    success(&run_in(directory.path(), &["create", "alpha"]));
    let root = workbays_root(directory.path());
    let alpha = manifest_field(&root.join("alpha"), "created_at");
    let zebra = manifest_field(&root.join("zebra"), "created_at");

    let stdout = success(&run_in(directory.path(), &["list", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "bays": [
                {
                    "path": root.join("alpha"),
                    "version": 1,
                    "slug": "alpha",
                    "created_at": alpha,
                },
                {
                    "path": root.join("zebra"),
                    "version": 1,
                    "slug": "zebra",
                    "created_at": zebra,
                },
            ],
        })
    );
}

#[test]
fn list_marks_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["create", "other"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let project = bay.join("project-x").join("src");
    fs::create_dir_all(&project).expect("creates the project directory");

    let stdout = success(&run_from(directory.path(), &project, &["list"]));

    assert!(
        stdout.contains("\n@ fix-retry "),
        "the current bay was not marked: {stdout}"
    );
    assert!(
        stdout.contains("\n  other "),
        "the other bay was marked: {stdout}"
    );
}

#[test]
fn list_archived_reports_the_name_restore_takes() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    let archived = only_archived(directory.path());
    let name = archived
        .file_name()
        .expect("the archive entry has a name")
        .to_string_lossy()
        .into_owned();
    let archived_at = manifest_field(&archived, "archived_at");

    let stdout = success(&run_in(directory.path(), &["list", "--archived"]));
    let live = success(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains(&format!("{name}  {}", &archived_at[..10])),
        "the archive row did not carry the restore name and date: {stdout}"
    );
    assert_eq!(
        stdout.lines().last(),
        Some("1 archived bay in ~/workbays/.archive")
    );
    assert_eq!(live, "No bays in ~/workbays\n");
}

#[test]
fn list_archived_prints_the_bays_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    let archived = only_archived(directory.path());
    let created_at = manifest_field(&archived, "created_at");
    let archived_at = manifest_field(&archived, "archived_at");

    let stdout = success(&run_in(directory.path(), &["list", "--archived", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "bays": [{
                "path": archived,
                "version": 1,
                "slug": "fix-retry",
                "created_at": created_at,
                "archived_at": archived_at,
            }],
        })
    );
}

#[test]
fn list_warns_about_a_directory_that_is_not_a_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    fs::create_dir_all(workbays_root(directory.path()).join("stray"))
        .expect("creates the stray directory");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains("fix-retry"),
        "the bay was not listed: {stdout}"
    );
    assert!(
        stderr.contains("warning: no bay at")
            && stderr.contains("stray")
            && stderr.contains("the directory has no workbay.json manifest"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_warns_about_a_manifest_it_cannot_parse() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    fs::write(bay.join("workbay.json"), "not json").expect("writes the manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert_eq!(stdout, "No bays in ~/workbays\n");
    assert!(
        stderr.contains("warning: parsing manifest"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_warns_about_a_live_bay_that_records_an_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        format!(
            "{{\"version\": 1, \"created_at\": \"{created_at}\", \"archived_at\": \"2026-11-20T01:02:03Z\"}}"
        ),
    )
    .expect("writes the manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains("fix-retry"),
        "the bay was not listed: {stdout}"
    );
    assert!(
        stderr.contains("is live, but its manifest records it as archived")
            && stderr.contains("close it again to repair it"),
        "unexpected stderr: {stderr}"
    );

    let (stdout, json_stderr) = success_reporting(&run_in(directory.path(), &["list", "--json"]));
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("the warnings spoiled the JSON on stdout");

    assert_eq!(
        value["bays"][0]["archived_at"],
        serde_json::json!("2026-11-20T01:02:03Z")
    );
    assert!(
        json_stderr.contains("is live, but its manifest records it as archived"),
        "unexpected stderr: {json_stderr}"
    );
}

#[test]
fn list_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let (_, project, _) = bay_with_project(directory.path());
    fs::write(project.join("dirty.txt"), "uncommitted\n").expect("writes a dirty file");
    let before = snapshot(directory.path());

    success(&run_in(directory.path(), &["list"]));
    success(&run_in(directory.path(), &["list", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay list changed the working tree"
    );
}

#[test]
fn list_archived_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let (_, project, _) = bay_with_project(directory.path());
    fs::write(project.join("dirty.txt"), "uncommitted\n").expect("writes a dirty file");
    success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force"],
    ));
    let before = snapshot(directory.path());

    success(&run_in(directory.path(), &["list"]));
    success(&run_in(directory.path(), &["list", "--json"]));
    success(&run_in(directory.path(), &["list", "--archived"]));
    success(&run_in(directory.path(), &["list", "--archived", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay list changed the working tree"
    );
}

#[test]
fn list_warns_about_an_archived_bay_that_records_no_archive_date() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    let archived = only_archived(directory.path());
    let created_at = manifest_field(&archived, "created_at");
    fs::write(
        archived.join("workbay.json"),
        format!("{{\"version\": 1, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes the manifest");
    let name = archived
        .file_name()
        .expect("the archive entry has a name")
        .to_string_lossy()
        .into_owned();

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list", "--archived"]));

    assert!(
        stdout.contains(&format!("{name}  {:<10}  -\n", "-")),
        "the row did not report an unknown date and summary: {stdout}"
    );
    assert!(
        stderr.contains("is archived, but its manifest records no archive date"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn list_warns_about_a_manifest_version_it_does_not_know() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(
        bay.join("workbay.json"),
        format!("{{\"version\": 2, \"created_at\": \"{created_at}\"}}"),
    )
    .expect("writes the manifest");

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["list"]));

    assert!(
        stdout.contains("fix-retry"),
        "the bay was not listed: {stdout}"
    );
    assert!(
        stderr.contains("was written as manifest version 2"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn projects_lists_checkouts_from_each_library_in_name_order() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo(&first.join("zebra"));
    create_repo(&first.join("gamma"));
    create_repo(&second.join("alpha"));
    write_library_config(directory.path(), &[&first, &second]);

    let stdout = success(&run_in(directory.path(), &["projects"]));

    assert_eq!(
        stdout,
        "  Name   Path\n  alpha  ~/second/alpha\n  gamma  ~/first/gamma\n  zebra  ~/first/zebra\n\n3 projects\n"
    );
}

#[test]
fn projects_lists_a_checkout_once_when_its_library_is_configured_twice() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    write_library_config(directory.path(), &[&library, &library]);

    let stdout = success(&run_in(directory.path(), &["projects"]));
    assert_eq!(stdout, "  Name   Path\n  alpha  ~/src/alpha\n\n1 project\n");

    let stdout = success(&run_in(directory.path(), &["projects", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [{
                "name": "alpha",
                "path": library.join("alpha"),
            }],
        })
    );
}

#[test]
fn projects_marks_a_shadowed_checkout_and_keeps_it_in_the_listing() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo(&first.join("alpha"));
    create_repo(&second.join("alpha"));
    write_library_config(directory.path(), &[&first, &second]);

    let stdout = success(&run_in(directory.path(), &["projects"]));
    assert_eq!(
        stdout,
        "  Name   Path\n  alpha  ~/first/alpha\n  alpha  ~/second/alpha (shadowed by ~/first/alpha)\n\n2 projects\n"
    );

    let stdout = success(&run_in(directory.path(), &["projects", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [
                {
                    "name": "alpha",
                    "path": first.join("alpha"),
                },
                {
                    "name": "alpha",
                    "path": second.join("alpha"),
                    "shadowed_by": first.join("alpha"),
                },
            ],
        })
    );
}

#[test]
fn projects_skips_entries_that_are_not_checkouts() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    fs::create_dir_all(library.join("plain")).expect("creates a plain directory");
    fs::write(library.join("notes.txt"), "notes\n").expect("writes a file");
    create_repo(&library.join("group").join("nested"));
    create_repo(&library.join(".hidden"));
    std::os::unix::fs::symlink(library.join("alpha"), library.join("linked"))
        .expect("creates a symlink");
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["projects"]));

    assert_eq!(stdout, "  Name   Path\n  alpha  ~/src/alpha\n\n1 project\n");
}

#[test]
fn projects_skips_a_missing_library_and_lists_the_ones_that_exist() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("missing");
    let present = directory.path().join("present");
    create_repo(&present.join("alpha"));
    write_library_config(directory.path(), &[&missing, &present]);

    let stdout = success(&run_in(directory.path(), &["projects"]));

    assert_eq!(
        stdout,
        "  Name   Path\n  alpha  ~/present/alpha\n\n1 project\n"
    );
}

#[test]
fn projects_reports_no_projects_when_none_are_configured() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["projects"]));
    assert_eq!(stdout, "No projects in the configured project libraries\n");

    let stdout = success(&run_in(directory.path(), &["projects", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value, serde_json::json!({"projects": []}));
}

#[test]
fn projects_fails_when_a_library_is_not_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let file = directory.path().join("not-a-directory");
    fs::write(&file, "not a library\n").expect("writes the file");
    write_library_config(directory.path(), &[&file]);

    let stderr = failure(&run_in(directory.path(), &["projects"]));

    assert!(
        stderr.starts_with(&format!("bay: reading project library {}:", file.display())),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn projects_writes_nothing() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    write_library_config(directory.path(), &[&library]);
    let before = snapshot(directory.path());

    success(&run_in(directory.path(), &["projects"]));
    success(&run_in(directory.path(), &["projects", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay projects changed the working tree"
    );
}

#[test]
fn libraries_update_fast_forwards_clean_checkouts_and_reports() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let alpha = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    add_project_to_library(directory.path(), &library, "beta", "beta");
    advance_remote(
        directory.path(),
        &alpha,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "✓ alpha updated (main)\n✓ beta already up to date (main)\n2 projects: 1 updated, 1 up to date\n"
    );
    let remote_tip = git_stdout(&alpha, &["rev-parse", "refs/heads/main"]);
    assert_eq!(
        git_stdout(&library.join("alpha"), &["rev-parse", "main"]),
        remote_tip
    );
    assert_eq!(
        fs::read_to_string(library.join("alpha").join("remote.txt")).expect("reads the file"),
        "updated\n"
    );
}

#[test]
fn libraries_update_json_reports_each_project() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let alpha = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    add_project_to_library(directory.path(), &library, "beta", "beta");
    advance_remote(
        directory.path(),
        &alpha,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "projects": [
                {
                    "name": "alpha",
                    "path": library.join("alpha"),
                    "branch": "main",
                    "status": "updated",
                },
                {
                    "name": "beta",
                    "path": library.join("beta"),
                    "branch": "main",
                    "status": "up_to_date",
                },
            ]
        })
    );
}

#[test]
fn libraries_update_fetches_but_leaves_a_dirty_default_branch() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    fs::write(source.join("README.md"), "local changes\n").expect("writes a file");
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: the working tree has changes\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        git_stdout(&source, &["rev-parse", "refs/remotes/origin/main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
    assert_eq!(
        fs::read_to_string(source.join("README.md")).expect("reads the file"),
        "local changes\n"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "projects": [{
                "name": "alpha",
                "path": source,
                "branch": "main",
                "status": "fetched",
                "reason": "the working tree has changes",
            }]
        })
    );
}

#[test]
fn libraries_update_fetches_but_leaves_a_checkout_with_untracked_files() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    fs::write(source.join("scratch.txt"), "untracked\n").expect("writes a file");
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: the working tree has changes\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("scratch.txt")).expect("reads the file"),
        "untracked\n"
    );
}

#[test]
fn libraries_update_does_not_overwrite_ignored_files() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "secret.txt\n", "ignore secret");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    fs::write(pusher.join("secret.txt"), "remote\n").expect("writes the file");
    git_in(&pusher, &["add", "-f", "secret.txt"]);
    git_in(
        &pusher,
        &["commit", "--quiet", "-m", "track an ignored path"],
    );
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::write(source.join("secret.txt"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: secret.txt\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("secret.txt")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_does_not_overwrite_an_ignored_file_on_a_rename_destination() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "new.txt\n", "ignore new");
    commit_file(&source, "old.txt", "old\n", "add old");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    git_in(&pusher, &["mv", "old.txt", "new.txt"]);
    git_in(&pusher, &["commit", "--quiet", "-m", "rename old"]);
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::write(source.join("new.txt"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: new.txt\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("old.txt")).expect("reads the tracked file"),
        "old\n"
    );
    assert_eq!(
        fs::read_to_string(source.join("new.txt")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_does_not_replace_an_ignored_file_with_a_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "build\n", "ignore build");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    fs::create_dir(pusher.join("build")).expect("creates the directory");
    fs::write(pusher.join("build/out.txt"), "remote\n").expect("writes the file");
    git_in(&pusher, &["add", "-f", "build/out.txt"]);
    git_in(&pusher, &["commit", "--quiet", "-m", "add a directory"]);
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::write(source.join("build"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: build\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("build")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_does_not_replace_an_ignored_directory_with_a_file() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    commit_file(&source, ".gitignore", "build/*\n", "ignore build contents");
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    let pusher = clone_remote(directory.path(), &remote, "alpha-pusher");
    fs::write(pusher.join("build"), "remote\n").expect("writes the file");
    git_in(&pusher, &["add", "-f", "build"]);
    git_in(&pusher, &["commit", "--quiet", "-m", "add a file"]);
    git_in(&pusher, &["push", "--quiet", "origin", "main"]);

    fs::create_dir(source.join("build")).expect("creates the directory");
    fs::write(source.join("build/local.txt"), "keep me\n").expect("writes ignored local state");
    let before = git_stdout(&source, &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: ignored or untracked files would be overwritten: build\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(
        fs::read_to_string(source.join("build/local.txt")).expect("reads the ignored file"),
        "keep me\n"
    );
}

#[test]
fn libraries_update_fetches_without_recurring_into_submodules() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("the path is UTF-8"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "--quiet", "-m", "add submodule"]);
    git_in(&source, &["push", "--quiet", "origin", "main"]);
    let missing = directory.path().join("missing-submodule.git");
    git_in(
        &source,
        &[
            "config",
            "submodule.vendor.url",
            missing.to_str().expect("the path is UTF-8"),
        ],
    );
    git_in(&source, &["config", "fetch.recurseSubmodules", "true"]);
    git_in(&source, &["config", "submodule.recurse", "true"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "✓ alpha already up to date (main)\n1 project: 1 up to date\n"
    );
}

#[test]
fn libraries_update_leaves_a_default_branch_checked_out_in_another_worktree() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    git_in(&source, &["switch", "-c", "feature"]);
    let linked = directory.path().join("linked");
    git_in(
        &source,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("the path is UTF-8"),
            "main",
        ],
    );
    let before = git_stdout(&source, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: main is checked out in another worktree\n1 project: 1 fetched only\n"
    );
    assert_eq!(git_stdout(&source, &["rev-parse", "main"]), before);
    assert_eq!(git_stdout(&linked, &["rev-parse", "HEAD"]), before);
    assert_eq!(
        git_stdout(&source, &["rev-parse", "refs/remotes/origin/main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_advances_the_default_branch_while_head_is_detached() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    let detached_at = git_stdout(&source, &["rev-parse", "HEAD"]);
    git_in(&source, &["switch", "--detach"]);
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(stdout, "✓ alpha updated (main)\n1 project: 1 updated\n");
    assert_eq!(
        git_stdout(&source, &["rev-parse", "HEAD"]),
        detached_at,
        "the detached HEAD was moved"
    );
    assert_eq!(
        git_stdout(&source, &["rev-parse", "main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_reports_when_the_local_default_branch_is_missing() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    git_in(&source, &["fetch", "--quiet", "origin"]);
    git_in(
        &source,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git_in(&source, &["switch", "--detach"]);
    git_in(&source, &["branch", "-D", "main"]);
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: no local main branch\n1 project: 1 fetched only\n"
    );
}

#[cfg(unix)]
#[test]
fn libraries_update_ignores_hooks_that_would_abort_git_operations() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );

    let beta_remote = add_project_to_library(directory.path(), &library, "beta", "beta");
    let beta = library.join("beta");
    git_in(&beta, &["switch", "-c", "feature"]);
    advance_remote(
        directory.path(),
        &beta_remote,
        "beta-pusher",
        "remote.txt",
        "updated\n",
    );

    for repository in [&source, &beta] {
        let hook = repository
            .join(".git")
            .join("hooks")
            .join("reference-transaction");
        fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("writes the hook");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))
            .expect("makes the hook executable");
    }
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "✓ alpha updated (main)\n✓ beta updated (main)\n2 projects: 2 updated\n"
    );
    for (repository, remote) in [(&source, &remote), (&beta, &beta_remote)] {
        assert_eq!(
            git_stdout(repository, &["rev-parse", "main"]),
            git_stdout(remote, &["rev-parse", "refs/heads/main"])
        );
    }
}

#[test]
fn libraries_update_advances_the_default_branch_when_another_branch_is_checked_out() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    let source = library.join("alpha");
    git_in(&source, &["switch", "-c", "feature"]);
    fs::write(source.join("README.md"), "feature work\n").expect("writes a file");
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(stdout, "✓ alpha updated (main)\n1 project: 1 updated\n");
    assert_eq!(
        git_stdout(&source, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(
        fs::read_to_string(source.join("README.md")).expect("reads the file"),
        "feature work\n"
    );
    assert_eq!(
        git_stdout(&source, &["rev-parse", "main"]),
        git_stdout(&remote, &["rev-parse", "refs/heads/main"])
    );
}

#[test]
fn libraries_update_reports_ahead_busy_and_diverged_branches() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let ahead = library.join("ahead");
    add_project_to_library(directory.path(), &library, "ahead", "ahead");
    commit_file(&ahead, "local.txt", "ahead\n", "ahead local");

    let busy_remote = add_project_to_library(directory.path(), &library, "busy", "busy");
    let busy = library.join("busy");
    let busy_before = git_stdout(&busy, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &busy_remote,
        "busy-pusher",
        "remote.txt",
        "updated\n",
    );
    fs::write(busy.join(".git").join("index.lock"), "").expect("writes the lock");

    let diverged_remote =
        add_project_to_library(directory.path(), &library, "diverged", "diverged");
    let diverged = library.join("diverged");
    commit_file(&diverged, "local.txt", "diverged\n", "diverged local");
    let diverged_before = git_stdout(&diverged, &["rev-parse", "main"]);
    advance_remote(
        directory.path(),
        &diverged_remote,
        "diverged-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- ahead fetched; main not updated: local main is ahead of origin/main\n- busy fetched; main not updated: the checkout is in the middle of an operation (index.lock)\n- diverged fetched; main not updated: local main has diverged from origin/main\n3 projects: 3 fetched only\n"
    );
    assert_eq!(git_stdout(&busy, &["rev-parse", "main"]), busy_before);
    assert_eq!(
        git_stdout(&busy, &["rev-parse", "refs/remotes/origin/main"]),
        git_stdout(&busy_remote, &["rev-parse", "refs/heads/main"])
    );
    assert_eq!(
        git_stdout(&diverged, &["rev-parse", "main"]),
        diverged_before
    );
}

#[test]
fn libraries_update_skips_a_project_without_an_origin() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    create_repo(&library.join("alpha"));
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha skipped: no origin remote\n1 project: 1 skipped\n"
    );
}

#[test]
fn libraries_update_continues_after_a_fetch_failure_and_exits_nonzero() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let missing = directory.path().join("missing.git");
    let alpha = library.join("alpha");
    create_repo_with_origin(&alpha, missing.to_str().expect("the path is UTF-8"));
    let beta_remote = add_project_to_library(directory.path(), &library, "beta", "beta");
    advance_remote(
        directory.path(),
        &beta_remote,
        "beta-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&library]);

    let output = run_in(directory.path(), &["libraries", "update"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 2 projects\n");
    assert!(
        stdout.starts_with("✗ alpha failed: "),
        "unexpected stdout: {stdout}"
    );
    assert!(stdout.ends_with("✓ beta updated (main)\n2 projects: 1 updated, 1 failed\n"));
    assert_eq!(
        git_stdout(&library.join("beta"), &["rev-parse", "main"]),
        git_stdout(&beta_remote, &["rev-parse", "refs/heads/main"])
    );

    let output = run_in(directory.path(), &["libraries", "update", "--json"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 2 projects\n");
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["projects"][0]["status"], "failed");
    assert_eq!(value["projects"][1]["status"], "up_to_date");
}

#[test]
fn libraries_update_reports_nothing_when_no_projects_are_configured() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));
    assert_eq!(stdout, "No projects in the configured project libraries\n");

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value, serde_json::json!({"projects": []}));
}

#[test]
fn libraries_update_reports_a_default_branch_origin_does_not_have() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = directory.path().join("empty-remote.git");
    create_bare_repo(&remote);
    let source = library.join("alpha");
    create_repo_with_origin(&source, remote.to_str().expect("the path is UTF-8"));
    write_library_config(directory.path(), &[&library]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "- alpha fetched; main not updated: origin has no main branch\n1 project: 1 fetched only\n"
    );
}

#[test]
fn libraries_update_fails_when_no_default_branch_is_known() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");
    let remote = directory.path().join("empty-remote.git");
    create_bare_repo(&remote);
    let source = library.join("alpha");
    create_repo_on(&source, "develop");
    git_in(
        &source,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("the path is UTF-8"),
        ],
    );
    write_library_config(directory.path(), &[&library]);

    let output = run_in(directory.path(), &["libraries", "update"]);
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert_eq!(stderr, "bay: update failed for 1 of 1 projects\n");
    assert!(
        stdout.starts_with("✗ alpha failed: cannot find the default branch:"),
        "unexpected stdout: {stdout}"
    );
    assert!(stdout.ends_with("1 project: 1 failed\n"));
}

#[test]
fn libraries_update_filters_and_accepts_repeated_library_paths() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let alpha_remote = add_project_to_library(directory.path(), &first, "alpha", "alpha");
    let beta_remote = add_project_to_library(directory.path(), &second, "beta", "beta");
    advance_remote(
        directory.path(),
        &alpha_remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    advance_remote(
        directory.path(),
        &beta_remote,
        "beta-pusher",
        "remote.txt",
        "updated\n",
    );
    let alpha_before = git_stdout(&first.join("alpha"), &["rev-parse", "main"]);
    write_library_config(directory.path(), &[&first, &second]);

    let first_arg = first.to_str().expect("the path is UTF-8");
    let second_arg = second.to_str().expect("the path is UTF-8");
    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--library", second_arg],
    ));
    assert_eq!(stdout, "✓ beta updated (main)\n1 project: 1 updated\n");
    assert_eq!(
        git_stdout(&first.join("alpha"), &["rev-parse", "main"]),
        alpha_before
    );

    let stdout = success(&run_in(
        directory.path(),
        &[
            "libraries",
            "update",
            "--library",
            second_arg,
            "--library",
            first_arg,
        ],
    ));
    assert_eq!(
        stdout,
        "✓ alpha updated (main)\n✓ beta already up to date (main)\n2 projects: 1 updated, 1 up to date\n"
    );

    let stderr = failure(&run_in(
        directory.path(),
        &["libraries", "update", "--library", "relative"],
    ));
    assert_eq!(
        stderr,
        "bay: --library must be an absolute path: relative\n"
    );

    let unknown = directory.path().join("unknown");
    let stderr = failure(&run_in(
        directory.path(),
        &[
            "libraries",
            "update",
            "--library",
            unknown.to_str().expect("the path is UTF-8"),
        ],
    ));
    assert_eq!(
        stderr,
        format!(
            "bay: project library {} is not configured\n",
            unknown.display()
        )
    );
}

#[test]
fn libraries_update_expands_a_tilde_in_the_library_option() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("lib");
    let remote = add_project_to_library(directory.path(), &library, "alpha", "alpha");
    advance_remote(
        directory.path(),
        &remote,
        "alpha-pusher",
        "remote.txt",
        "updated\n",
    );
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\n\n[[project_library]]\npath = \"~/lib\"\n",
            workbays_root(directory.path()).display()
        ),
    );

    let stdout = success(&run_in(
        directory.path(),
        &["libraries", "update", "--library", "~/lib"],
    ));

    assert_eq!(stdout, "✓ alpha updated (main)\n1 project: 1 updated\n");
}

#[test]
fn libraries_update_includes_shadowed_checkouts() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let first_remote = add_project_to_library(directory.path(), &first, "alpha", "first-alpha");
    let second_remote = add_project_to_library(directory.path(), &second, "alpha", "second-alpha");
    advance_remote(
        directory.path(),
        &first_remote,
        "first-pusher",
        "remote.txt",
        "updated\n",
    );
    advance_remote(
        directory.path(),
        &second_remote,
        "second-pusher",
        "remote.txt",
        "updated\n",
    );
    write_library_config(directory.path(), &[&first, &second]);

    let stdout = success(&run_in(directory.path(), &["libraries", "update"]));

    assert_eq!(
        stdout,
        "✓ alpha updated (main)\n✓ alpha updated (main)\n2 projects: 2 updated\n"
    );
    for (library, remote) in [(&first, &first_remote), (&second, &second_remote)] {
        assert_eq!(
            git_stdout(&library.join("alpha"), &["rev-parse", "main"]),
            git_stdout(remote, &["rev-parse", "refs/heads/main"])
        );
    }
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from https://example.invalid/repo.git\n"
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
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
            "--bay",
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
            "source": null,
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
        "✓ Added project repo to ~/workbays/fix-retry/repo from https://example.invalid/repo.git\n"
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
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
        let stderr = failure(&run_in(
            directory.path(),
            &["add", url, "--bay", "fix-retry"],
        ));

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

    let stderr = failure(&run_in(
        directory.path(),
        &["add", url, "--bay", "fix-retry"],
    ));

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

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "ext::sh", "--bay", "fix-retry"],
    ));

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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "Fix-Retry",
        ],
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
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
        &[
            "add",
            "https://example.invalid/repo.git",
            "--bay",
            "fix-retry",
        ],
    ));

    assert_eq!(
        stderr,
        "bay: workbays_root uses ~ but HOME is not set to an absolute path\n"
    );
}

#[test]
fn add_takes_the_bay_option_before_the_target() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    create_repo_with_origin(&library.join("repo"), "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stdout = success(&run_in(
        directory.path(),
        &["add", "--bay", "fix-retry", "repo"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert!(
        workbays_root(directory.path())
            .join("fix-retry")
            .join("repo")
            .join(".git")
            .is_dir(),
        "the project was not added to the named bay"
    );
}

#[test]
fn add_copies_a_project_from_the_library() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");

    let stdout = success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert_eq!(
        fs::read_to_string(bay.join("repo").join("README.md")).expect("reads"),
        "readme\n"
    );
    assert!(
        bay.join("repo").join(".git").is_dir(),
        "the project is not a full checkout"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/repo.git",
        "the copy did not keep the source's origin"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["remote", "get-url", "local"]).trim(),
        source.display().to_string(),
        "the copy does not record where it came from"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(
        git_stdout(&bay.join("repo"), &["status", "--porcelain"]),
        ""
    );
    assert_eq!(
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        manifest,
        "adding a project changed the manifest"
    );
    assert_eq!(
        git_stdout(&source, &["status", "--porcelain"]),
        "",
        "copying changed the source"
    );
}

#[test]
fn add_copies_only_tracked_entries_and_discards_uncommitted_changes() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::write(source.join(".gitignore"), "node_modules\n").expect("writes the ignore file");
    git_in(&source, &["add", ".gitignore"]);
    git_in(&source, &["commit", "-m", "ignore"]);
    fs::create_dir_all(source.join("node_modules")).expect("creates ignored output");
    fs::write(source.join("node_modules/junk.js"), "junk\n").expect("writes ignored output");
    fs::write(source.join("scratch.txt"), "scratch\n").expect("writes an untracked file");
    fs::write(source.join("README.md"), "changed\n").expect("changes a tracked file");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        fs::read_to_string(bay.join("README.md")).expect("reads"),
        "readme\n",
        "the copy kept an uncommitted change"
    );
    assert!(
        !bay.join("node_modules").exists(),
        "the copy kept ignored output"
    );
    assert!(
        !bay.join("scratch.txt").exists(),
        "the copy kept an untracked file"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
    assert_eq!(
        fs::read_to_string(source.join("README.md")).expect("reads"),
        "changed\n",
        "copying changed the source"
    );
    assert!(source.join("node_modules/junk.js").exists());
    assert!(source.join("scratch.txt").exists());
}

#[cfg(unix)]
#[test]
fn add_copies_a_tracked_symlink_whose_target_is_missing() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    std::os::unix::fs::symlink("missing.txt", source.join("dangling")).expect("creates the link");
    git_in(&source, &["add", "dangling"]);
    git_in(&source, &["commit", "-m", "link"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        fs::read_link(bay.join("dangling")).expect("reads the link"),
        Path::new("missing.txt")
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
}

#[test]
fn add_by_name_starts_from_origin_when_the_local_default_branch_differs() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("src");

    let behind_remote = add_project_to_library(directory.path(), &library, "behind", "behind");
    advance_remote(
        directory.path(),
        &behind_remote,
        "behind-pusher",
        "remote.txt",
        "behind remote\n",
    );
    git_in(&library.join("behind"), &["fetch", "--quiet", "origin"]);

    let ahead_remote = add_project_to_library(directory.path(), &library, "ahead", "ahead");
    let ahead_source = library.join("ahead");
    git_in(&ahead_source, &["fetch", "--quiet", "origin"]);
    commit_file(&ahead_source, "local-only.txt", "ahead\n", "ahead local");
    let ahead_source_tip = git_stdout(&ahead_source, &["rev-parse", "main"]);

    let diverged_remote =
        add_project_to_library(directory.path(), &library, "diverged", "diverged");
    let diverged_source = library.join("diverged");
    commit_file(
        &diverged_source,
        "local-only.txt",
        "diverged\n",
        "diverged local",
    );
    advance_remote(
        directory.path(),
        &diverged_remote,
        "diverged-pusher",
        "remote.txt",
        "diverged remote\n",
    );
    git_in(&diverged_source, &["fetch", "--quiet", "origin"]);

    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    for name in ["ahead", "behind", "diverged"] {
        success(&run_in(
            directory.path(),
            &["add", name, "--bay", "fix-retry"],
        ));
    }

    let remote_tip = |remote: &Path| git_stdout(remote, &["rev-parse", "refs/heads/main"]);
    assert_eq!(
        git_stdout(&bay.join("behind"), &["rev-parse", "HEAD"]),
        remote_tip(&behind_remote)
    );
    assert_eq!(
        fs::read_to_string(bay.join("behind").join("remote.txt")).expect("reads the file"),
        "behind remote\n"
    );
    assert_eq!(
        git_stdout(&bay.join("ahead"), &["rev-parse", "HEAD"]),
        remote_tip(&ahead_remote)
    );
    assert!(!bay.join("ahead").join("local-only.txt").exists());
    assert_eq!(
        git_stdout(&ahead_source, &["rev-parse", "main"]),
        ahead_source_tip,
        "copying changed the source's local branch"
    );
    assert_eq!(
        git_stdout(&bay.join("diverged"), &["rev-parse", "HEAD"]),
        remote_tip(&diverged_remote)
    );
    assert!(!bay.join("diverged").join("local-only.txt").exists());
    assert_eq!(
        fs::read_to_string(bay.join("diverged").join("remote.txt")).expect("reads the file"),
        "diverged remote\n"
    );

    git_in(&bay.join("ahead"), &["fetch", "--quiet", "local"]);
    assert_eq!(
        git_stdout(
            &bay.join("ahead"),
            &["rev-parse", "refs/remotes/local/main"]
        ),
        ahead_source_tip,
        "the source's local commit is not recoverable from the copy"
    );
}

#[test]
fn add_by_name_starts_on_the_default_branch_and_drops_inherited_work() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(&source, &["switch", "-c", "other-task"]);
    fs::write(source.join("work.md"), "work\n").expect("writes a file");
    git_in(&source, &["add", "work.md"]);
    git_in(&source, &["commit", "-m", "work"]);
    fs::write(source.join("README.md"), "stashed\n").expect("changes a tracked file");
    git_in(&source, &["stash"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(
        git_stdout(
            &bay,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"]
        )
        .trim(),
        "main",
        "the copy kept a branch that belongs to another task"
    );
    assert_eq!(
        git_stdout(&bay, &["stash", "list"]),
        "",
        "the copy kept the source's stash"
    );
    assert!(!bay.join("work.md").exists());

    assert!(
        git_stdout(&source, &["branch", "--list", "other-task"]).contains("other-task"),
        "copying removed the source's branch"
    );
    assert_eq!(
        git_stdout(&source, &["stash", "list"]).lines().count(),
        1,
        "copying removed the source's stash"
    );
}

#[test]
fn add_by_name_uses_the_branch_the_remote_records_as_default() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_on(&source, "staging");
    git_in(
        &source,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ],
    );
    git_in(
        &source,
        &["update-ref", "refs/remotes/origin/staging", "HEAD"],
    );
    git_in(
        &source,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/staging",
        ],
    );
    // No local branch, so the branch has to come from the remote's record.
    git_in(&source, &["checkout", "--detach"]);
    git_in(&source, &["branch", "-D", "staging"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "staging"
    );
}

#[test]
fn add_by_name_falls_back_to_master() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    create_repo_with_origin(&library.join("repo"), "https://example.invalid/repo.git");
    git_in(&library.join("repo"), &["branch", "-m", "main", "master"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "master"
    );
}

#[test]
fn add_by_name_fails_when_no_default_branch_is_known() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_on(&source, "develop");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: copying {} into {}: cannot find the default branch: refs/remotes/origin/HEAD does not name one that exists, and there is no local main or master; the directory was removed\n",
            source.display(),
            bay.join("repo").display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_refuses_a_repository_that_is_busy() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    fs::write(source.join(".git").join("index.lock"), "").expect("writes the lock");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot copy {}: it is in the middle of an operation (index.lock); finish or stop it and retry\n",
            source.display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_refuses_a_repository_without_commits() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    fs::create_dir_all(&source).expect("creates the repository directory");
    git_in(&source, &["init", "--initial-branch=main"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot copy {}: the repository has no commits\n",
            source.display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_warns_when_the_source_has_no_origin() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert_eq!(
        stderr,
        "warning: ~/library/repo has no remote, so the project's only remote is the checkout it came from\n"
    );
    assert_eq!(
        git_stdout(&bay, &["remote", "get-url", "local"]).trim(),
        source.display().to_string()
    );
}

#[test]
fn add_by_name_reports_the_project_as_json() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stdout = success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay.join("repo"),
            "name": "repo",
            "url": "https://example.invalid/repo.git",
            "source": source,
        })
    );
}

#[test]
fn add_by_name_searches_libraries_in_order() {
    let directory = TempDir::new().expect("temp dir");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo_with_origin(&first.join("repo"), "https://example.invalid/first.git");
    create_repo_with_origin(&second.join("repo"), "https://example.invalid/second.git");
    write_library_config(directory.path(), &[&first, &second]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["remote", "get-url", "origin"]).trim(),
        "https://example.invalid/first.git"
    );
    assert_eq!(
        git_stdout(&bay, &["remote", "get-url", "local"]).trim(),
        first.join("repo").display().to_string()
    );
}

#[test]
fn add_by_name_skips_missing_libraries_and_plain_directories() {
    let directory = TempDir::new().expect("temp dir");
    let missing = directory.path().join("missing");
    let plain = directory.path().join("plain");
    let real = directory.path().join("real");
    fs::create_dir_all(plain.join("repo")).expect("creates a directory that is not a repository");
    create_repo_with_origin(&real.join("repo"), "https://example.invalid/repo.git");
    write_library_config(directory.path(), &[&missing, &plain, &real]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stdout = success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stdout.ends_with("from ~/real/repo\n"),
        "unexpected stdout: {stdout}"
    );
}

#[test]
fn add_by_name_does_not_treat_a_worktree_as_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let checkout = directory.path().join("checkout");
    create_repo(&checkout);
    let library = directory.path().join("library");
    fs::create_dir_all(&library).expect("creates the library");
    let worktree = library.join("repo");
    git_in(
        &checkout,
        &[
            "worktree",
            "add",
            "-b",
            "linked",
            worktree.to_str().expect("a UTF-8 path"),
        ],
    );
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\" in any project library: searched {}\n",
            library.display()
        )
    );
}

#[test]
fn add_cleans_ignored_files_inside_a_tracked_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::write(source.join(".gitignore"), "generated\n").expect("writes the ignore file");
    fs::create_dir_all(source.join("src/generated")).expect("creates the ignored directory");
    fs::write(source.join("src/main.rs"), "fn main() {}\n").expect("writes a tracked file");
    fs::write(source.join("src/generated/out.rs"), "generated\n").expect("writes ignored output");
    git_in(&source, &["add", ".gitignore", "src/main.rs"]);
    git_in(&source, &["commit", "-m", "src"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        bay.join("src/main.rs").exists(),
        "the tracked file inside the directory was not copied"
    );
    assert!(
        !bay.join("src/generated").exists(),
        "the copy kept ignored output inside a tracked directory"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
    assert!(
        source.join("src/generated/out.rs").exists(),
        "copying changed the source"
    );
}

#[test]
fn add_cleans_an_initialised_submodule() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    fs::write(source.join("vendor/junk.txt"), "junk\n").expect("writes inside the submodule");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        !bay.join("vendor/junk.txt").exists(),
        "the copy kept an untracked file inside a submodule"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
    assert_eq!(
        git_stdout(&bay, &["submodule", "status"]).lines().count(),
        1,
        "the submodule did not come along"
    );
}

#[test]
fn add_does_not_recurse_into_submodules_when_recording_local_branches() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo(&source);
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    let missing = directory.path().join("missing-submodule.git");
    git_in(
        &source,
        &[
            "config",
            "submodule.vendor.url",
            missing.to_str().expect("a UTF-8 path"),
        ],
    );
    git_in(&source, &["config", "fetch.recurseSubmodules", "true"]);
    git_in(&source, &["config", "submodule.recurse", "true"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        "✓ Added project repo to ~/workbays/fix-retry/repo from ~/library/repo\n"
    );
    assert_eq!(
        stderr,
        "warning: ~/library/repo has no remote, so the project's only remote is the checkout it came from\n"
    );
    assert_eq!(
        git_stdout(&bay, &["rev-parse", "main"]),
        git_stdout(&source, &["rev-parse", "main"])
    );
    assert_eq!(
        git_stdout(&bay, &["rev-parse", "refs/remotes/local/main"]),
        git_stdout(&source, &["rev-parse", "main"])
    );
}

/// Creates a source whose `main` records one submodule commit and whose
/// `feature` branch, checked out, records another.
fn create_source_with_a_moved_submodule(directory: &Path, library: &Path) -> PathBuf {
    let submodule = directory.join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    git_in(&source, &["switch", "-q", "-c", "feature"]);
    git_in(
        &source.join("vendor"),
        &["commit", "-q", "--allow-empty", "-m", "ahead"],
    );
    git_in(&source, &["add", "vendor"]);
    git_in(&source, &["commit", "-q", "-m", "bump the submodule"]);
    source
}

#[test]
fn add_reports_a_submodule_that_does_not_match_the_default_branch() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    create_source_with_a_moved_submodule(directory.path(), &library);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains(
            "the submodule vendor does not match the default branch, or holds something git will not clean"
        ),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn add_does_not_let_the_copied_configuration_update_submodules() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = create_source_with_a_moved_submodule(directory.path(), &library);
    // With recursion on, a switch would update the submodule instead of
    // leaving it disagreeing with the branch.
    git_in(&source, &["config", "submodule.recurse", "true"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("the submodule vendor does not match the default branch"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn add_refuses_a_source_whose_module_directories_are_linked() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    let modules = directory.path().join("modules");
    fs::rename(source.join(".git/modules"), &modules).expect("moves the module directories");
    std::os::unix::fs::symlink(&modules, source.join(".git/modules"))
        .expect("links the module directories");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("is a link, so the copy would share it with the source"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn add_refuses_a_source_whose_submodule_git_directory_is_linked() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    let vendor = directory.path().join("vendor-module");
    fs::rename(source.join(".git/modules/vendor"), &vendor)
        .expect("moves the submodule git directory");
    std::os::unix::fs::symlink(&vendor, source.join(".git/modules/vendor"))
        .expect("links the submodule git directory");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("is not a directory, so the copy is not self-contained"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        !workbays_root(directory.path())
            .join("fix-retry")
            .join("repo")
            .exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_reports_a_worktree_created_inside_a_tracked_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::create_dir_all(source.join("vendor")).expect("creates the vendor directory");
    fs::write(source.join("vendor/tracked.txt"), "v\n").expect("writes a tracked file");
    git_in(&source, &["add", "vendor/tracked.txt"]);
    git_in(&source, &["commit", "-m", "vendor"]);
    git_in(&source, &["worktree", "add", "-q", "vendor/linked"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("vendor/linked is an untracked repository, which git will not remove"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn add_drops_worktree_registrations_from_a_submodule() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let submodule = directory.path().join("submodule-source");
    create_repo(&submodule);
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(
        &source,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule.to_str().expect("a UTF-8 path"),
            "vendor",
        ],
    );
    git_in(&source, &["commit", "-m", "submodule"]);
    // A linked worktree outside the source, which the copy cannot carry.
    let linked = directory.path().join("linked");
    git_in(
        &source.join("vendor"),
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("a UTF-8 path"),
        ],
    );
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay.join("vendor"), &["worktree", "list"])
            .lines()
            .count(),
        1,
        "the copy kept a worktree registration that names a checkout outside the bay"
    );
}

#[test]
fn add_reports_an_untracked_repository_inside_the_source() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::create_dir_all(source.join("vendor")).expect("creates the vendor directory");
    fs::write(source.join("vendor/tracked.txt"), "v\n").expect("writes a tracked file");
    git_in(&source, &["add", "vendor/tracked.txt"]);
    git_in(&source, &["commit", "-m", "vendor"]);
    create_repo(&source.join("vendor/thing"));
    // The copied configuration would hide the leftover from a plain status.
    git_in(&source, &["config", "status.showUntrackedFiles", "no"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: copying {} into {}: the copy is not clean: vendor/thing is an untracked repository, which git will not remove; remove it from the source or ignore it; the directory was removed\n",
            source.display(),
            bay.join("repo").display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_reports_an_untracked_repository_below_an_untracked_directory() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    fs::create_dir_all(source.join("vendor")).expect("creates the vendor directory");
    fs::write(source.join("vendor/tracked.txt"), "v\n").expect("writes a tracked file");
    git_in(&source, &["add", "vendor/tracked.txt"]);
    git_in(&source, &["commit", "-m", "vendor"]);
    create_repo(&source.join("vendor/sub/thing"));
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert!(
        stderr.contains("vendor/sub/thing is an untracked repository, which git will not remove"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn add_ignores_a_hook_that_would_abort_the_copy() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    let hook = source.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("writes the hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("makes it executable");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert!(
        bay.join(".git/hooks/reference-transaction").exists(),
        "the copy lost the hooks it will run later"
    );
}

#[cfg(unix)]
#[test]
fn add_ignores_a_hook_that_would_abort_the_local_fetch() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    // Without this, fetch records the remote's head by itself and the copy's
    // own recording is not what the assertion below sees.
    git_in(&source, &["config", "fetch.followRemoteHEAD", "never"]);
    let hook = source.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("writes the hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("makes it executable");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    let (_, stderr) = success_reporting(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));
    assert!(
        stderr.contains("has no remote"),
        "unexpected stderr: {stderr}"
    );

    // The fetch and the head it records run through the same suppression as
    // every other write the copy makes. An unsuppressed one is aborted by the
    // hook, and the head is then missing.
    assert_eq!(
        git_stdout(
            &bay,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/remotes/local/main"
            ]
        )
        .trim(),
        "refs/remotes/local/main"
    );
    assert_eq!(
        git_stdout(
            &bay,
            &["symbolic-ref", "--quiet", "refs/remotes/local/HEAD"]
        )
        .trim(),
        "refs/remotes/local/main"
    );
}

#[test]
fn add_by_name_does_not_warn_about_a_source_that_has_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/origin.git");
    git_in(&source, &["remote", "rename", "origin", "upstream"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    // A remote other than `origin` is still somewhere to push, so the project
    // gets neither the warning nor a fetch of the checkout it came from.
    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(
            &bay,
            &["for-each-ref", "--format=%(refname)", "refs/remotes/local"],
        ),
        ""
    );
}

#[test]
fn add_drops_worktree_registrations_from_the_copy() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    let linked = directory.path().join("linked");
    git_in(
        &source,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            linked.to_str().expect("a UTF-8 path"),
        ],
    );
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    let worktrees = git_stdout(&bay, &["worktree", "list"]);
    assert_eq!(
        worktrees.lines().count(),
        1,
        "the copy carries another checkout's worktree registrations: {worktrees}"
    );
    assert!(
        !worktrees.contains(linked.to_str().expect("a UTF-8 path")),
        "the copy names a checkout outside the bay: {worktrees}"
    );
    assert_eq!(git_stdout(&bay, &["status", "--porcelain"]), "");
}

#[test]
fn add_by_name_uses_the_branch_origin_head_names_when_it_exists_locally() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(&source, &["branch", "develop"]);
    git_in(
        &source,
        &[
            "update-ref",
            "refs/remotes/origin/develop",
            "refs/heads/develop",
        ],
    );
    git_in(
        &source,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/develop",
        ],
    );
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "develop",
        "the remote's recorded default lost to a local main"
    );
}

#[test]
fn add_by_name_prefers_main_over_master() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo_with_origin(&source, "https://example.invalid/repo.git");
    git_in(&source, &["branch", "master"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path())
        .join("fix-retry")
        .join("repo");

    success(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        git_stdout(&bay, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
}

#[test]
fn add_by_name_refuses_a_repository_mid_rebase() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    fs::create_dir_all(source.join(".git/rebase-merge")).expect("creates the marker directory");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: cannot copy {}: it is in the middle of an operation (rebase-merge); finish or stop it and retry\n",
            source.display()
        )
    );
    assert!(
        !bay.join("repo").exists(),
        "a refused copy left a directory"
    );
}

#[test]
fn add_by_name_ignores_a_bare_repository() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    fs::create_dir_all(&library).expect("creates the library");
    git_in(&library, &["init", "--bare", "repo"]);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\" in any project library: searched {}\n",
            library.display()
        )
    );
}

#[cfg(unix)]
#[test]
fn add_by_name_ignores_a_checkout_whose_git_directory_is_a_symlink() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    let source = library.join("repo");
    create_repo(&source);
    let elsewhere = directory.path().join("elsewhere");
    fs::rename(source.join(".git"), &elsewhere).expect("moves the git directory");
    std::os::unix::fs::symlink(&elsewhere, source.join(".git")).expect("links the git directory");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\" in any project library: searched {}\n",
            library.display()
        )
    );
}

#[test]
fn add_by_name_ignores_a_directory_inside_a_checkout() {
    let directory = TempDir::new().expect("temp dir");
    let library = directory.path().join("library");
    fs::create_dir_all(library.join("repo")).expect("creates the directory");
    create_repo(&library);
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\" in any project library: searched {}\n",
            library.display()
        )
    );
}

#[test]
fn add_by_name_fails_when_no_library_is_configured() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\n",
            workbays_root(directory.path()).display()
        ),
    );
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "repo", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: no project named \"repo\": no project libraries are configured; add a [[project_library]] entry to {}\n",
            path.display()
        )
    );
}

#[test]
fn add_rejects_a_name_that_is_a_path() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(
        directory.path(),
        &["add", "../escape", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stderr,
        "bay: invalid project name \"../escape\": use the name of a directory in a project library, not a path or a URL\n"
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
    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn status_takes_the_bay_option_with_an_equals_sign() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay=fix-retry"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
}

#[test]
fn optional_bay_commands_reject_a_positional_bay() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");

    for arguments in [
        &["add", "repo", "fix-retry"][..],
        &["status", "fix-retry"][..],
        &["close", "fix-retry"][..],
    ] {
        let stderr = failure(&run_in(directory.path(), arguments));
        assert!(
            stderr.contains("unexpected argument 'fix-retry'"),
            "unexpected stderr for {arguments:?}: {stderr}"
        );
    }

    assert!(
        bay.is_dir(),
        "a rejected positional command changed the bay"
    );
}

#[test]
fn bay_option_is_not_global() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));

    let stderr = failure(&run_in(directory.path(), &["--bay", "fix-retry", "status"]));

    assert!(
        stderr.contains("unexpected argument '--bay'"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        workbays_root(directory.path()).join("fix-retry").is_dir(),
        "the rejected command changed the bay"
    );
}

#[test]
fn status_reports_the_bay_that_holds_the_working_directory() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_from(directory.path(), &bay, &["status"]));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n")
    );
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

    let stdout = success(&run_from(directory.path(), &nested, &["status"]));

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

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry-two"],
    ));

    assert_eq!(
        stdout,
        format!("✓ Bay fix-retry-two at ~/workbays/fix-retry-two, created {created_at}\n")
    );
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
    let (stdout, _) =
        success_reporting(&run_from(directory.path(), &renamed, &["status", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value,
        serde_json::json!({
            "path": &renamed,
            "version": 1,
            "slug": "My Bay",
            "created_at": &created_at,
            "status": "clean",
            "projects": [],
        })
    );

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
            "discarded": null,
            "warnings": [],
        })
    );
    assert_eq!(stderr, CLOSE_LEFT_BEHIND_WARNING);
}

#[test]
fn status_prints_the_bay_as_json() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_from(
        directory.path(),
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay,
            "version": 1,
            "slug": "fix-retry",
            "created_at": created_at,
            "status": "clean",
            "projects": [],
        })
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
        &["status", "--bay", "fix-retry"],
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
        &["status", "--bay", "fix-retry"],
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
        &["status", "--bay", "notes"],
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
        &["status", "--bay", "Fix-Retry"],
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
        &["status", "--bay", "fix-retry"],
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
            "warning: {} was written as manifest version 2; this version of bay understands version 1\n",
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
        &["status", "--bay", "fix-retry"],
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
fn status_writes_nothing_into_a_bay_with_no_projects() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let before = snapshot(directory.path());

    // A project is where the writes can happen: git refreshes its own index
    // cache, and testing a branch for containment leaves unreferenced objects.
    // What bay itself must not do is change a reference or the manifest, which
    // `status_does_not_change_a_project` covers.
    success(&run_from(directory.path(), &bay, &["status"]));
    success(&run_from(directory.path(), &bay, &["status", "--json"]));

    assert_eq!(
        before,
        snapshot(directory.path()),
        "bay status changed the working tree"
    );
}

#[test]
fn status_does_not_change_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());

    // An unpushed branch makes the check do everything it can, including the
    // merge that decides whether the branch is already in the remote. A stash
    // makes it read `refs/stash`, which is the other way a reference could be
    // moved by accident.
    fs::write(project.join("README.md"), "stashed\n").expect("writes a file");
    git_in(&project, &["stash", "push", "--quiet", "-m", "a stash"]);
    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "wip\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "wip work"]);
    let manifest = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");
    let refs = git_stdout(
        &project,
        &["for-each-ref", "--format=%(refname) %(objectname)"],
    );

    success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        refs,
        git_stdout(
            &project,
            &["for-each-ref", "--format=%(refname) %(objectname)"]
        ),
        "bay status moved a reference"
    );
    assert_eq!(
        manifest,
        fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest"),
        "bay status rewrote the manifest"
    );
}

#[test]
fn status_reports_a_clean_project() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        value,
        serde_json::json!({
            "path": bay,
            "version": 1,
            "slug": "fix-retry",
            "created_at": created_at,
            "status": "clean",
            "projects": [{
                "name": "project-x",
                "path": project,
                "url": remote,
                "remotes": ["local", "origin"],
                "status": "clean",
                "changes": [],
                "stashes": [],
                "branches": [],
                "detached": null,
                "unreadable": null,
            }],
        })
    );
}

#[test]
fn status_reports_uncommitted_changes_and_leaves_out_ignored_files() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // Committed first, so the ignore file itself is not one of the changes.
    fs::write(project.join(".gitignore"), "ignored/\n").expect("writes the ignore file");
    git_in(&project, &["add", ".gitignore"]);
    git_in(
        &project,
        &["commit", "--quiet", "-m", "ignore build output"],
    );
    git_in(&project, &["push", "--quiet", "origin", "main"]);

    fs::write(project.join("README.md"), "changed\n").expect("modifies a tracked file");
    fs::write(project.join("notes.md"), "scratch\n").expect("writes an untracked file");
    fs::write(project.join("staged.md"), "staged\n").expect("writes a staged file");
    git_in(&project, &["add", "staged.md"]);
    fs::create_dir_all(project.join("ignored")).expect("creates an ignored directory");
    fs::write(project.join("ignored").join("output"), "x").expect("writes an ignored file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M README.md\n    ?? notes.md\n    A staged.md\n"
        )
    );
}

#[test]
fn status_does_not_report_a_file_git_ignores() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join(".gitignore"), "ignored/\n").expect("writes the ignore file");
    git_in(&project, &["add", ".gitignore"]);
    git_in(
        &project,
        &["commit", "--quiet", "-m", "ignore build output"],
    );
    git_in(&project, &["push", "--quiet", "origin", "main"]);
    fs::create_dir_all(project.join("ignored")).expect("creates an ignored directory");
    fs::write(project.join("ignored").join("output"), "x").expect("writes an ignored file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_stops_listing_changes_after_ten_and_still_counts_them() {
    let directory = TempDir::new().expect("temp dir");
    let (_, project, _) = bay_with_project(directory.path());

    for index in 0..12 {
        fs::write(project.join(format!("note-{index}.md")), "scratch\n")
            .expect("writes an untracked file");
    }

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout.lines().last().expect("a last line"),
        "    ... and 2 more",
        "unexpected report: {stdout}"
    );
    assert_eq!(
        stdout.matches("?? note-").count(),
        10,
        "unexpected report: {stdout}"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["projects"][0]["changes"]
            .as_array()
            .expect("an array")
            .len(),
        12,
        "the JSON dropped changes the text left out"
    );
}

#[test]
fn status_reports_a_submodule_that_moved_or_changed() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // A submodule source with two commits, so the submodule can be left on a
    // commit the project does not record.
    let source = directory.path().join("sub-source");
    create_repo(&source);
    fs::write(source.join("README.md"), "second\n").expect("modifies a tracked file");
    git_in(&source, &["commit", "--quiet", "-am", "second"]);
    git_in(
        &project,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "--quiet",
            source.to_str().expect("the path is UTF-8"),
            "sub",
        ],
    );
    git_in(&project, &["commit", "--quiet", "-am", "add the submodule"]);
    git_in(&project, &["push", "--quiet", "origin", "main"]);

    // A submodule in sync with the commit the project records is not a
    // finding, so a check that reported every submodule would be caught here.
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        ),
        "a submodule in sync with the project was reported as a change"
    );

    // A project can configure git to leave submodule changes out. The check
    // passes the flag that overrides it, so the drift is still reported.
    git_in(&project, &["config", "diff.ignoreSubmodules", "all"]);

    let submodule = project.join("sub");
    let recorded = git_stdout(&project, &["rev-parse", "HEAD:sub"]);

    git_in(&submodule, &["checkout", "--quiet", "HEAD^"]);
    assert_ne!(
        git_stdout(&submodule, &["rev-parse", "HEAD"]),
        recorded,
        "the submodule did not move off the commit the project records"
    );
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M sub\n"
        ),
        "a submodule on another commit was not reported"
    );

    // Back on the commit the project records, with a change inside it, which is
    // drift the same flag has to reveal, so the submodule has to be on the
    // recorded commit for this to be a change inside it.
    git_in(&submodule, &["checkout", "--quiet", "main"]);
    assert_eq!(
        git_stdout(&submodule, &["rev-parse", "HEAD"]),
        recorded,
        "the submodule did not return to the commit the project records"
    );
    fs::write(submodule.join("README.md"), "changed\n").expect("modifies a tracked file");
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M sub\n"
        ),
        "a submodule changed inside was not reported"
    );

    // Untracked content inside the submodule is drift too, and git has a
    // setting that hides only that, so the flags have to keep it as well.
    git_in(&submodule, &["restore", "--quiet", "README.md"]);
    assert_eq!(
        git_stdout(&submodule, &["status", "--porcelain"]),
        "",
        "the submodule is not back to its committed content"
    );
    fs::write(submodule.join("untracked.txt"), "scratch\n").expect("writes an untracked file");
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    M sub\n"
        ),
        "a submodule with untracked content was not reported"
    );
}

#[test]
fn status_reports_stashes_and_close_refuses_them() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "first change\n").expect("modifies a tracked file");
    git_in(&project, &["stash", "push", "--quiet", "-m", "first stash"]);
    let first = git_stdout(&project, &["rev-parse", "stash@{0}"]);
    fs::write(project.join("README.md"), "second change\n").expect("modifies a tracked file");
    git_in(
        &project,
        &["stash", "push", "--quiet", "-m", "second stash"],
    );
    let second = git_stdout(&project, &["rev-parse", "stash@{0}"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    stash stash@{{0}}: On main: second stash\n    stash stash@{{1}}: On main: first stash\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["status"],
        serde_json::json!("dirty"),
        "a stash did not make the bay dirty"
    );
    assert_eq!(
        value["projects"][0]["stashes"],
        serde_json::json!([
            {
                "reference": "stash@{0}",
                "commit": second.trim(),
                "message": "On main: second stash",
            },
            {
                "reference": "stash@{1}",
                "commit": first.trim(),
                "message": "On main: first stash",
            },
        ])
    );

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: project-x has 2 stashes; use --force to archive it anyway\n",
            bay.display()
        )
    );
    assert!(bay.is_dir(), "a refused close moved the bay");

    let (_, stderr) = success_reporting(&run_in(
        directory.path(),
        &["close", "--bay", "fix-retry", "--force"],
    ));
    assert_eq!(
        stderr,
        "warning: forced close archived work that is not stored anywhere else: project-x has 2 stashes\n"
    );
}

#[test]
fn status_reports_a_stash_whose_change_is_on_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The stashed change is committed and pushed as well, so nothing in it is
    // unreachable from the remote. The stash itself is still work that only
    // this checkout holds, and reporting it is why a stash is not judged by
    // containment the way a branch is.
    fs::write(project.join("README.md"), "landed upstream\n").expect("modifies a tracked file");
    git_in(
        &project,
        &["stash", "push", "--quiet", "-m", "landed upstream"],
    );
    git_in(&project, &["stash", "apply", "--quiet"]);
    git_in(&project, &["commit", "--quiet", "-am", "landed upstream"]);
    git_in(&project, &["push", "--quiet", "origin", "main"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    stash stash@{{0}}: On main: landed upstream\n"
        )
    );
}

#[test]
fn status_does_not_report_a_stash_after_it_is_dropped() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "stashed\n").expect("modifies a tracked file");
    git_in(&project, &["stash", "push", "--quiet", "-m", "a stash"]);
    git_in(&project, &["stash", "drop", "--quiet"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_reports_a_branch_whose_commits_are_on_no_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch fix-retry: 1 commit on no remote\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["status"],
        serde_json::json!("dirty"),
        "the bay's status was not derived from its projects"
    );
    assert_eq!(
        value["projects"][0]["branches"],
        serde_json::json!([{"name": "fix-retry", "commits_on_no_remote": 1}])
    );

    git_in(&project, &["push", "--quiet", "-u", "origin", "fix-retry"]);
    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_does_not_report_a_branch_squash_merged_into_the_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);
    squash_merge_upstream(directory.path(), &project, &remote, "fix-retry");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_reports_a_branch_with_a_commit_added_after_the_squash() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);
    squash_merge_upstream(directory.path(), &project, &remote, "fix-retry");

    fs::write(project.join("later.txt"), "later\n").expect("writes a file");
    git_in(&project, &["add", "later.txt"]);
    git_in(
        &project,
        &["commit", "--quiet", "-m", "work after the squash"],
    );

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch fix-retry: 2 commits on no remote\n"
        )
    );
}

#[test]
fn status_does_not_count_a_branch_that_only_the_local_remote_holds() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The library checkout has a branch the project was copied without. It
    // comes back through the `local` remote, which names another checkout
    // rather than anything on a remote.
    let source = directory.path().join("src").join("project-x");
    git_in(&source, &["switch", "--quiet", "-c", "other-work"]);
    fs::write(source.join("other.txt"), "other\n").expect("writes a file");
    git_in(&source, &["add", "other.txt"]);
    git_in(&source, &["commit", "--quiet", "-m", "other work"]);

    git_in(&project, &["fetch", "--quiet", "local"]);
    git_in(
        &project,
        &["switch", "--quiet", "-c", "from-local", "local/other-work"],
    );

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch from-local: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_reports_a_detached_head_holding_a_commit_on_no_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "--detach"]);
    fs::write(project.join("README.md"), "detached\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "detached work"]);
    let commit = git_stdout(&project, &["rev-parse", "HEAD"]);
    let commit = commit.trim();

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    detached HEAD at {commit}\n"
        )
    );

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        value["projects"][0]["detached"],
        serde_json::json!({"commit": commit})
    );
}

#[test]
fn status_does_not_report_a_detached_head_at_a_published_commit() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "--detach", "origin/main"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

#[test]
fn status_reports_a_project_it_cannot_inspect() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    // A git directory that is a file is a linked worktree or a submodule, whose
    // git data lives outside the bay.
    fs::create_dir_all(bay.join("broken")).expect("creates the directory");
    fs::write(bay.join("broken").join(".git"), "gitdir: ../elsewhere\n")
        .expect("writes the git file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  broken: dirty\n    cannot be inspected: its git directory is not a directory inside it, so it is a linked worktree, a submodule, or git cannot read it\n"
        )
    );

    // What could not be read is unknown rather than absent, so the project does
    // not also claim to have no remote.
    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(value["projects"][0]["remotes"], serde_json::json!([]));
    assert!(
        value["projects"][0]["unreadable"].is_string(),
        "the reason was not reported: {stdout}"
    );
}

#[test]
fn status_reports_nothing_it_read_before_a_project_broke() {
    let directory = TempDir::new().expect("temp dir");
    let (_bay, project, _) = bay_with_project(directory.path());

    // A corrupt index makes `git status` fail while `git remote` still answers,
    // so the project's remote is known and the rest of it is not.
    fs::write(project.join(".git/index"), "not an index\n").expect("corrupts the index");

    let stdout = success(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    let project = &value["projects"][0];

    assert!(project["unreadable"].is_string(), "{stdout}");
    assert_eq!(project["remotes"], serde_json::json!([]), "{stdout}");
    assert_eq!(project["changes"], serde_json::json!([]), "{stdout}");
    assert_eq!(project["branches"], serde_json::json!([]), "{stdout}");
    assert_eq!(project["detached"], serde_json::json!(null), "{stdout}");

    // Where the project came from is still reported, because it was read before
    // the failure and does not depend on it.
    assert!(project["url"].is_string(), "{stdout}");
}

#[test]
fn status_does_not_merge_against_a_default_branch_that_is_not_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // Local work that only this checkout has: the branch, and a squash merge of
    // it into `main` that was never pushed. The squash leaves `main`'s tree
    // already holding the branch's content without holding its commits.
    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "wip\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "wip work"]);
    git_in(&project, &["switch", "--quiet", "main"]);
    git_in(&project, &["merge", "--quiet", "--squash", "wip"]);
    git_in(&project, &["commit", "--quiet", "-m", "squash wip"]);

    // A hand-edited record of the remote's default branch, pointing at a local
    // branch. Merging against it would find the work already there. Retargeting
    // it also puts local `main`'s commit under `refs/remotes`, which is why
    // `main` itself is not reported: the first test is git's own answer about
    // what the remote references hold, and this guard only covers the
    // containment test that follows it.
    git_in(
        &project,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/heads/main",
        ],
    );

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch wip: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_does_not_report_a_directory_that_is_not_a_project() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, _, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::create_dir_all(bay.join("scratch")).expect("creates a scratch directory");
    fs::write(bay.join("notes.md"), "notes\n").expect("writes a file in the bay root");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: clean\n"
        )
    );
}

/// A bay holding one project copied from a library checkout with no `origin`,
/// so the project's only remote is the `local` one pointing at that checkout.
fn bay_with_local_only_project(directory: &Path) -> (PathBuf, PathBuf) {
    let source = directory.join("src").join("no-origin");
    create_repo(&source);
    // Newer git records a remote's default branch on fetch by itself, so that
    // is turned off here. The copy has to record it, because that is what makes
    // the containment test work on every git version bay supports.
    git_in(&source, &["config", "fetch.followRemoteHEAD", "never"]);
    let library = directory.join("src");
    write_library_config(directory, &[&library]);
    success(&run_in(directory, &["create", "fix-retry"]));
    let (_, stderr) = success_reporting(&run_in(
        directory,
        &["add", "no-origin", "--bay", "fix-retry"],
    ));
    assert!(
        stderr.contains("has no remote"),
        "unexpected stderr: {stderr}"
    );

    let bay = workbays_root(directory).join("fix-retry");
    let project = bay.join("no-origin");
    (bay, project)
}

#[test]
fn status_checks_a_project_against_the_local_checkout_it_came_from() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project) = bay_with_local_only_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The copy records what the checkout held, so the branch the project
    // started on is stored there rather than counted as its whole history.
    let recorded = git_stdout(
        &project,
        &["for-each-ref", "--format=%(refname)", "refs/remotes/local"],
    );
    assert!(
        recorded
            .lines()
            .any(|line| line == "refs/remotes/local/main"),
        "the copy did not record the checkout's branches: {recorded}"
    );
    // Newer git records a remote's head on fetch, so the helper turns that off
    // and this can only come from the copy recording it.
    assert_eq!(
        git_stdout(
            &project,
            &["symbolic-ref", "--quiet", "refs/remotes/local/HEAD"]
        )
        .trim(),
        "refs/remotes/local/main"
    );

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  no-origin: clean\n"
        )
    );
    assert_eq!(
        stderr,
        "warning: no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine\n"
    );

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &["status", "--bay", "fix-retry", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(
        stderr,
        "warning: no-origin has no remote other than the checkout it was copied from, so its work is stored only on this machine\n"
    );
    assert_eq!(
        value["projects"][0]["remotes"],
        serde_json::json!(["local"])
    );
    assert_eq!(value["projects"][0]["status"], serde_json::json!("clean"));
    assert_eq!(value["projects"][0]["branches"], serde_json::json!([]));
}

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
fn status_reports_a_commit_the_local_checkout_does_not_have() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project) = bay_with_local_only_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    fs::write(project.join("README.md"), "changed\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "local work"]);

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  no-origin: dirty\n    branch main: 1 commit on no remote\n"
        )
    );
    assert_eq!(stderr, "");

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: no-origin has 1 branch with commits on no remote; use --force to archive it anyway\n",
            bay.display()
        )
    );
}

#[test]
fn add_does_not_fetch_local_for_a_project_that_has_a_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (_bay, project, _remote) = bay_with_project(directory.path());

    // `local` is left out of the checks for a project that has a remote of its
    // own, so nothing is read from it and nothing is recorded.
    assert_eq!(
        git_stdout(
            &project,
            &["for-each-ref", "--format=%(refname)", "refs/remotes/local"],
        ),
        ""
    );
}

#[test]
fn status_does_not_report_a_branch_squash_merged_into_the_local_checkout() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project) = bay_with_local_only_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    // The branch exists only in the bay.
    git_in(&project, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(project.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);

    // The checkout the project came from takes the same change by squash.
    let source = directory.path().join("src").join("no-origin");
    git_in(&source, &["switch", "--quiet", "-c", "fix-retry"]);
    fs::write(source.join("README.md"), "branch work\n").expect("writes a file");
    git_in(&source, &["commit", "--quiet", "-am", "branch work"]);
    git_in(&source, &["switch", "--quiet", "main"]);
    git_in(&source, &["merge", "--quiet", "--squash", "fix-retry"]);
    git_in(&source, &["commit", "--quiet", "-m", "squash of fix-retry"]);
    // The branch is deleted on merge, as it is in the flow this tests, so the
    // bay's commit is on no remote reference and only containment can store it.
    git_in(&source, &["branch", "--quiet", "-D", "fix-retry"]);

    // Containment is judged against what this bay last fetched.
    git_in(&project, &["fetch", "--quiet", "local"]);

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  no-origin: clean\n"
        )
    );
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
fn status_reports_a_project_with_no_remote_at_all() {
    let directory = TempDir::new().expect("temp dir");
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");

    // A checkout made in the bay by hand has nowhere to store anything.
    let handmade = bay.join("handmade");
    create_repo(&handmade);

    let (stdout, stderr) =
        success_reporting(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  handmade: dirty\n    no remote to push to, so nothing in it is stored anywhere else\n"
        )
    );
    assert_eq!(stderr, "");

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: handmade has no remote to push to, so nothing in it is stored anywhere else; use --force to archive it anyway\n",
            bay.display()
        )
    );
}

#[test]
fn status_does_not_let_a_tag_hide_an_unpushed_branch() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, _) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "wip\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "wip work"]);
    // A tag of the same name at a published commit shadows the branch when git
    // is given the short name, which is how a branch reported clean could be
    // archived with its work nowhere else.
    git_in(&project, &["tag", "wip", "origin/main"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch wip: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_reports_a_branch_git_cannot_merge_into_the_remote() {
    let directory = TempDir::new().expect("temp dir");
    let (bay, project, remote) = bay_with_project(directory.path());
    let created_at = manifest_field(&bay, "created_at");

    git_in(&project, &["switch", "--quiet", "-c", "wip"]);
    fs::write(project.join("README.md"), "from the branch\n").expect("writes a file");
    git_in(&project, &["commit", "--quiet", "-am", "branch work"]);

    // The remote moves the same file a different way, so merging the branch
    // into it conflicts instead of settling either way. A branch git cannot
    // judge is not stored.
    let other = directory.path().join("other");
    git_in(
        directory.path(),
        &[
            "clone",
            "--quiet",
            remote.to_str().expect("the path is UTF-8"),
            "other",
        ],
    );
    fs::write(other.join("README.md"), "from main\n").expect("writes a file");
    git_in(&other, &["commit", "--quiet", "-am", "main work"]);
    git_in(&other, &["push", "--quiet", "origin", "main"]);
    git_in(&project, &["fetch", "--quiet", "origin"]);

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  project-x: dirty\n    branch wip: 1 commit on no remote\n"
        )
    );
}

#[test]
fn status_reports_every_project_in_order() {
    let directory = TempDir::new().expect("temp dir");
    add_project(directory.path(), "beta");
    add_project(directory.path(), "alpha");
    let library = directory.path().join("src");
    write_library_config(directory.path(), &[&library]);
    success(&run_in(directory.path(), &["create", "fix-retry"]));
    success(&run_in(
        directory.path(),
        &["add", "beta", "--bay", "fix-retry"],
    ));
    success(&run_in(
        directory.path(),
        &["add", "alpha", "--bay", "fix-retry"],
    ));

    let bay = workbays_root(directory.path()).join("fix-retry");
    let created_at = manifest_field(&bay, "created_at");
    fs::write(bay.join("beta").join("README.md"), "beta\n").expect("writes a file");
    fs::write(bay.join("alpha").join("README.md"), "alpha\n").expect("writes a file");

    let stdout = success(&run_in(directory.path(), &["status", "--bay", "fix-retry"]));
    assert_eq!(
        stdout,
        format!(
            "✓ Bay fix-retry at ~/workbays/fix-retry, created {created_at}\n  alpha: dirty\n    M README.md\n  beta: dirty\n    M README.md\n"
        )
    );

    let stderr = failure(&run_in(directory.path(), &["close", "--bay", "fix-retry"]));
    assert_eq!(
        stderr,
        format!(
            "bay: refusing to close bay {}: alpha has 1 uncommitted change; beta has 1 uncommitted change; use --force to archive it anyway\n",
            bay.display()
        )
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
fn status_reports_an_invalid_slug_before_the_configuration() {
    let directory = TempDir::new().expect("temp dir");

    // With no usable HOME the configuration cannot be resolved either, so the
    // slug error proves which of the two is checked first.
    let stderr = failure(&run_without_home(
        directory.path(),
        &["status", "--bay", "Fix-Retry"],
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
        &["status", "--bay", "fix-retry"],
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

/// The warning `bay close` prints when it archived the bay but the shell did
/// not move out of it, for the bay these tests close.
fn close_not_moved_warning(directory: &Path, reason: &str) -> String {
    let archived = only_archived(directory);
    format!(
        "warning: archived bay fix-retry at ~/workbays/.archive/{}, but the shell did not change directory: {reason}\n",
        archived.file_name().expect("a name").to_string_lossy()
    )
}

/// Creates a bay and closes it again, returning the archive entry's name.
fn archived_bay(directory: &Path) -> String {
    success(&run_in(directory, &["create", "fix-retry"]));
    success_reporting(&run_from(
        directory,
        directory,
        &["close", "--bay", "fix-retry"],
    ));
    let archived_at = manifest_field(&only_archived(directory), "archived_at");

    format!("{}-fix-retry", archive_stamp(&archived_at))
}

/// A canonical UTC timestamp for `days` before the current second.
fn timestamp_days_ago(days: i64) -> String {
    let now = jiff::Timestamp::now();
    let at = jiff::Timestamp::from_second(now.as_second() - days * 86_400).expect("timestamp");

    at.to_string()
}

/// The manifest of an archived bay with the chosen creation and archive dates.
fn archived_manifest(archived_at: &str) -> String {
    format!(
        "{{\"version\": 1, \"created_at\": \"2026-01-01T00:00:00Z\", \"archived_at\": \"{archived_at}\"}}"
    )
}

/// Writes a directory in the archive with the manifest text, when given.
fn write_archived_entry(directory: &Path, entry_name: &str, manifest: Option<&str>) -> PathBuf {
    let path = workbays_root(directory).join(".archive").join(entry_name);
    fs::create_dir_all(&path).expect("creates the archive entry");
    if let Some(manifest) = manifest {
        fs::write(path.join("workbay.json"), manifest).expect("writes the manifest");
    }
    path
}

/// Writes an archived bay with the chosen live slug and archive date.
fn write_archived_bay(directory: &Path, slug: &str, archived_at: &str) -> PathBuf {
    let entry_name = format!("{}-{slug}", archive_stamp(archived_at));
    let manifest = archived_manifest(archived_at);
    write_archived_entry(directory, &entry_name, Some(&manifest))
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

/// The bundled workbay skill.
fn workbay() -> &'static agent::Skill {
    agent::Skill::find("workbay").expect("the workbay skill is bundled")
}

/// The bundled stub with its revision replaced.
fn stub_with_revision(revision: &str) -> String {
    workbay().stub().replace(
        &format!("version: \"{}\"", workbay().revision()),
        &format!("version: \"{revision}\""),
    )
}

/// Writes a file at the bundled workbay skill's path in a skill store.
fn write_stub_at(root: &Path, content: &str) -> PathBuf {
    let path = root.join("skills").join("workbay").join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    fs::write(&path, content).expect("writes the skill");
    path
}

fn skill_path(store: &str, skill: &agent::Skill) -> String {
    format!("{store}/skills/{}/SKILL.md", skill.name)
}

/// One block of `bay skills status` output.
fn status_block(skill: &agent::Skill, detail: &str) -> String {
    format!("{}\n  {detail}\n", skill.name)
}

/// The output `bay skills status` prints when `workbay` is described by
/// `detail` and no other skill is installed.
fn status_output(store: &str, detail: &str) -> String {
    let mut out = status_block(workbay(), detail);
    for skill in agent::Skill::stubbed().filter(|skill| skill.name != workbay().name) {
        out.push('\n');
        out.push_str(&status_block(
            skill,
            &format!("not installed under {store}"),
        ));
    }

    out
}

/// The catalog `bay skills list` prints.
fn catalog_output() -> String {
    let blocks: Vec<String> = agent::Skill::all()
        .iter()
        .map(|skill| format!("{}\n  {}", skill.name, skill.description()))
        .collect();

    blocks.join("\n\n") + "\n"
}

/// The output `bay skills install` prints for every bundled skill.
fn install_output(store: &str, changed: bool) -> String {
    agent::Skill::stubbed()
        .map(|skill| {
            let path = skill_path(store, skill);
            if changed {
                format!(
                    "✓ Installed {} skill {} to {path}\n",
                    skill.name,
                    skill.revision()
                )
            } else {
                format!(
                    "✓ {} skill {} is already installed at {path}\n",
                    skill.name,
                    skill.revision()
                )
            }
        })
        .collect()
}

/// The output `bay skills update` prints when `installed` names the only stub
/// present in the store.
fn update_output(store: &str, installed: Option<(&str, bool)>) -> String {
    agent::Skill::stubbed()
        .map(|skill| match installed {
            Some((name, changed)) if name == skill.name => {
                let path = skill_path(store, skill);
                if changed {
                    format!(
                        "✓ Updated {} skill {} at {path}\n",
                        skill.name,
                        skill.revision()
                    )
                } else {
                    format!(
                        "✓ {} skill {} is already installed at {path}\n",
                        skill.name,
                        skill.revision()
                    )
                }
            }
            _ => format!(
                "{} skill is not installed under {store}; run bay skills install --dir {store}\n",
                skill.name
            ),
        })
        .collect()
}

/// The output `bay skills remove` prints when `removed` names the only stub
/// present in the store.
fn remove_output(store: &str, removed: Option<(&str, Option<u64>)>) -> String {
    agent::Skill::stubbed()
        .map(|skill| match removed {
            Some((name, revision)) if name == skill.name => match revision {
                Some(revision) => format!(
                    "✓ Removed {} skill {revision} at {}\n",
                    skill.name,
                    skill_path(store, skill)
                ),
                None => format!(
                    "✓ Removed {} skill at {}\n",
                    skill.name,
                    skill_path(store, skill)
                ),
            },
            _ => format!("{} skill is not installed under {store}\n", skill.name),
        })
        .collect()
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

#[test]
fn skills_status_reports_the_store_while_the_create_check_is_off() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "check_installed_skills = false\n");
    let store = directory.path().join("store");
    write_stub_at(&store, &stub_with_revision("0"));

    let (stdout, stderr) = success_reporting(&run_in(
        directory.path(),
        &[
            "skills",
            "status",
            "--dir",
            store.to_str().expect("a text path"),
        ],
    ));

    assert_eq!(stderr, "");
    assert!(stdout.starts_with("workbay\n  older at "), "{stdout}");
}

#[test]
fn skills_list_reports_the_catalog() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["skills", "list"]));

    assert_eq!(stdout, catalog_output());
    for skill in agent::Skill::all() {
        assert!(
            stdout.contains(&skill.description()),
            "unexpected output: {stdout}"
        );
    }
}

#[test]
fn skills_list_prints_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["skills", "list", "--json"]));
    let listed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    for (entry, skill) in listed
        .as_array()
        .expect("an array")
        .iter()
        .zip(agent::Skill::all())
    {
        assert_eq!(entry["name"], serde_json::json!(skill.name));
        assert_eq!(entry["description"], serde_json::json!(skill.description()));
        assert!(entry.get("version").is_none(), "{entry}");
    }
}

#[test]
fn skills_list_rejects_the_removed_directory_flag() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "list",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert!(
        stderr.contains("unexpected argument '--dir'"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn skills_get_prints_every_guide() {
    let directory = TempDir::new().expect("temp dir");

    for skill in agent::Skill::all() {
        let stdout = success(&run_in(directory.path(), &["skills", "get", skill.name]));

        assert_eq!(stdout, skill.guide);
        assert!(!stdout.starts_with("---"), "{stdout}");
        assert!(stdout.ends_with('\n'));
    }
}

#[test]
fn skills_get_prints_json() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "get", "workbay", "--json"],
    ));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value["name"], serde_json::json!("workbay"));
    assert_eq!(
        value["description"],
        serde_json::json!(workbay().description())
    );
    assert_eq!(value["content"], serde_json::json!(workbay().guide));
    assert!(value.get("version").is_none(), "{value}");
}

#[test]
fn skills_get_rejects_an_unknown_skill() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_in(directory.path(), &["skills", "get", "other"]));

    assert_eq!(
        stderr,
        "bay: unknown skill \"other\"; run bay skills list to see the bundled skills\n"
    );
}

#[test]
fn guide_without_a_stub_is_listed_and_printed_but_not_installed_or_checked() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let admin = agent::Skill::find("workbay-admin").expect("the workbay-admin guide is bundled");

    let listed = success(&run_in(directory.path(), &["skills", "list", "--json"]));
    let listed: serde_json::Value = serde_json::from_str(&listed).expect("stdout is not JSON");
    assert!(
        listed
            .as_array()
            .expect("an array")
            .iter()
            .any(|entry| entry["name"] == "workbay-admin"),
        "{listed}"
    );

    let guide = success(&run_in(
        directory.path(),
        &["skills", "get", "workbay-admin"],
    ));
    assert_eq!(guide, admin.guide);

    let guide_json = success(&run_in(
        directory.path(),
        &["skills", "get", "workbay-admin", "--json"],
    ));
    let guide_json: serde_json::Value =
        serde_json::from_str(&guide_json).expect("stdout is not JSON");
    assert_eq!(guide_json["name"], serde_json::json!("workbay-admin"));
    assert_eq!(
        guide_json["description"],
        serde_json::json!(admin.description())
    );
    assert_eq!(guide_json["content"], serde_json::json!(admin.guide));
    assert!(guide_json.get("version").is_none(), "{guide_json}");

    success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg],
    ));
    assert!(!store.join("skills").join("workbay-admin").exists());

    let status = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert!(!status.contains("workbay-admin"), "{status}");

    for command in ["update", "remove"] {
        let output = success(&run_in(
            directory.path(),
            &["skills", command, "--dir", store_arg, "--json"],
        ));
        let entries: serde_json::Value = serde_json::from_str(&output).expect("stdout is not JSON");
        assert!(
            entries
                .as_array()
                .expect("an array")
                .iter()
                .all(|entry| entry["name"] != "workbay-admin"),
            "{entries}"
        );
    }
}

#[test]
fn skills_status_reports_every_state() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = skill_path("~/store", workbay());

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output("~/store", "not installed under ~/store")
    );

    write_stub_at(&store, workbay().stub());
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output("~/store", &format!("current at {path}, revision 2"))
    );

    write_stub_at(&store, &stub_with_revision("0"));
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output(
            "~/store",
            &format!("older at {path}, revision 0 installed, revision 2 bundled")
        )
    );

    write_stub_at(&store, &stub_with_revision("9"));
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output(
            "~/store",
            &format!("newer at {path}, revision 9 installed, revision 2 bundled")
        )
    );

    write_stub_at(&store, "different");
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg],
    ));
    assert_eq!(
        stdout,
        status_output(
            "~/store",
            &format!("unexpected at {path}: the file has no readable frontmatter")
        )
    );
}

#[test]
fn skills_status_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    write_stub_at(&store, workbay().stub());

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg, "--json"],
    ));
    let reported: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(reported[0]["name"], serde_json::json!("workbay"));
    assert_eq!(
        reported[0]["path"],
        serde_json::json!(skill_path(store_arg, workbay()))
    );
    assert_eq!(reported[0]["state"], serde_json::json!("current"));
    assert_eq!(
        reported[0]["installed_revision"],
        serde_json::json!(workbay().revision())
    );
    assert_eq!(
        reported[0]["bundled_revision"],
        serde_json::json!(workbay().revision())
    );
    assert!(reported[0]["reason"].is_null(), "{reported}");
    assert_eq!(reported[1]["state"], serde_json::json!("not_installed"));
    assert!(reported[1]["installed_revision"].is_null(), "{reported}");
    assert!(reported[1]["reason"].is_null(), "{reported}");
    assert_eq!(
        reported[1]["bundled_revision"],
        serde_json::json!(
            agent::Skill::find("working-in-a-bay")
                .expect("the conduct skill is bundled")
                .revision()
        )
    );

    write_stub_at(&store, "different");
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "status", "--dir", store_arg, "--json"],
    ));
    let reported: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(reported[0]["state"], serde_json::json!("unexpected"));
    assert_eq!(
        reported[0]["reason"],
        serde_json::json!("the file has no readable frontmatter")
    );
}

#[test]
fn skills_install_writes_the_stubs_and_is_idempotent() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg],
    ));
    assert_eq!(stdout, install_output("~/store", true));
    for skill in agent::Skill::stubbed() {
        assert_eq!(
            fs::read_to_string(store.join("skills").join(skill.name).join("SKILL.md"))
                .expect("reads the skill"),
            skill.stub()
        );
    }
    assert!(
        !store.join("skills").join("workbay-admin").exists(),
        "the guide with no stub was installed"
    );

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg],
    ));
    assert_eq!(stdout, install_output("~/store", false));
}

#[test]
fn skills_install_refuses_to_replace_a_different_file() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: {}: the file has no readable frontmatter; run bay skills install --dir {} --force to replace it\n",
            path.display(),
            store.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        "different"
    );
}

#[test]
fn skills_install_refuses_an_older_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("0"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: the workbay skill at {} is revision 0, older than the bundled revision {}; run bay skills update --dir {} to refresh it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        stub_with_revision("0")
    );
}

#[test]
fn skills_install_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to downgrade the workbay skill at {} from revision 9 to revision {}: it was installed by a newer version of bay; run bay skills update --dir {} --force to downgrade it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
}

#[test]
fn skills_install_replaces_an_empty_directory_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, install_output("~/store", true));
    assert!(path.is_file());
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[cfg(unix)]
#[test]
fn skills_install_replaces_a_dangling_link_with_force() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let target = directory
        .path()
        .join("dotfiles")
        .join("missing")
        .join("SKILL.md");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, install_output("~/store", true));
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

#[test]
fn skills_install_refuses_a_directory_that_holds_another_file() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");
    fs::write(path.join("notes.md"), "notes").expect("writes a file beside the path");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert!(
        stderr.starts_with(&format!("bay: writing skill {}: ", path.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(stderr.contains("Directory not empty"), "{stderr}");
    assert!(path.join("notes.md").is_file());
}

#[test]
fn skills_install_replaces_a_different_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "install",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, install_output("~/store", true));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn skills_install_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "install", "--dir", store_arg, "--json"],
    ));
    let installed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    for (entry, skill) in installed
        .as_array()
        .expect("an array")
        .iter()
        .zip(agent::Skill::stubbed())
    {
        assert_eq!(entry["name"], serde_json::json!(skill.name));
        assert_eq!(entry["revision"], serde_json::json!(skill.revision()));
        assert_eq!(entry["changed"], serde_json::json!(true));
        assert!(entry.get("version").is_none(), "{entry}");
    }
}

#[test]
fn skills_update_refreshes_an_older_stub() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = write_stub_at(&store, &stub_with_revision("0"));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg],
    ));
    assert_eq!(stdout, update_output("~/store", Some(("workbay", true))));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg],
    ));
    assert_eq!(stdout, update_output("~/store", Some(("workbay", false))));
}

#[test]
fn skills_update_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "update",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to downgrade the workbay skill at {} from revision 9 to revision {}: it was installed by a newer version of bay; run bay skills update --dir {} --force to downgrade it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        stub_with_revision("9")
    );
}

#[test]
fn skills_update_replaces_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--force"],
    ));

    assert_eq!(stdout, update_output("~/store", Some(("workbay", true))));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn skills_update_refuses_an_unrecognised_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "update",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: {}: the file has no readable frontmatter; run bay skills install --dir {} --force to replace it\n",
            path.display(),
            store.display()
        )
    );
}

#[test]
fn skills_update_replaces_an_unrecognised_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let path = write_stub_at(&store, "different");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--force"],
    ));

    assert_eq!(stdout, update_output("~/store", Some(("workbay", true))));
    assert_eq!(
        fs::read_to_string(path).expect("reads the skill"),
        workbay().stub()
    );
}

#[test]
fn skills_update_reports_a_missing_skill() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "update",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(stdout, update_output("~/store", None));
}

#[test]
fn skills_update_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    write_stub_at(&store, &stub_with_revision("0"));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--json"],
    ));
    let updated: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    for (entry, skill) in updated
        .as_array()
        .expect("an array")
        .iter()
        .zip(agent::Skill::stubbed())
    {
        assert_eq!(entry["name"], serde_json::json!(skill.name));
        assert_eq!(entry["revision"], serde_json::json!(skill.revision()));
        assert!(entry.get("version").is_none(), "{entry}");
    }
    assert_eq!(
        updated[0]["installed"],
        serde_json::json!(true),
        "{updated}"
    );
    assert_eq!(updated[0]["changed"], serde_json::json!(true));
    assert_eq!(updated[1]["installed"], serde_json::json!(false));
    assert_eq!(updated[1]["changed"], serde_json::json!(false));

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "update", "--dir", store_arg, "--json"],
    ));
    let updated: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    assert_eq!(updated[0]["changed"], serde_json::json!(false));

    let empty = TempDir::new().expect("temp dir");
    let empty_store = empty.path().join("store");
    let stdout = success(&run_in(
        empty.path(),
        &[
            "skills",
            "update",
            "--dir",
            empty_store.to_str().expect("a UTF-8 path"),
            "--json",
        ],
    ));
    let updated: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");
    for entry in updated.as_array().expect("an array") {
        assert_eq!(entry["installed"], serde_json::json!(false));
        assert_eq!(entry["changed"], serde_json::json!(false));
    }
}

#[test]
fn skills_remove_deletes_the_stub_and_its_empty_directory() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, workbay().stub());

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stdout,
        remove_output("~/store", Some(("workbay", Some(workbay().revision()))))
    );
    assert!(!path.exists());
    assert!(!store.join("skills").join(workbay().name).exists());
    assert!(
        store.join("skills").is_dir(),
        "the skills directory was removed"
    );
}

#[test]
fn skills_remove_reports_a_missing_skill() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", None));
    assert!(!store.exists(), "a missing store was created");
}

#[test]
fn skills_remove_refuses_a_newer_stub_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: refusing to remove the workbay skill at {}: revision 9 is newer than the bundled revision {}; run bay skills remove --dir {} --force to remove it\n",
            path.display(),
            workbay().revision(),
            store.display()
        )
    );
    assert!(path.is_file());
}

#[test]
fn skills_remove_deletes_a_newer_stub_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, &stub_with_revision("9"));

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", Some(("workbay", Some(9)))));
    assert!(!path.exists());
}

#[test]
fn skills_remove_refuses_an_unrecognised_file_without_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stderr,
        format!(
            "bay: {}: the file has no readable frontmatter; run bay skills remove --dir {} --force to remove it\n",
            path.display(),
            store.display()
        )
    );
    assert!(path.is_file());
}

#[test]
fn skills_remove_deletes_an_empty_directory_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", Some(("workbay", None))));
    assert!(!path.exists());
    assert!(!store.join("skills").join(workbay().name).exists());
    assert!(store.join("skills").is_dir());
}

#[test]
fn skills_remove_refuses_a_directory_that_holds_another_file() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = store.join("skills/workbay/SKILL.md");
    fs::create_dir_all(&path).expect("creates a directory at the skill path");
    fs::write(path.join("notes.md"), "notes").expect("writes a file beside the path");

    let stderr = failure(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert!(
        stderr.starts_with(&format!("bay: removing skill {}: ", path.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(stderr.contains("Directory not empty"), "{stderr}");
    assert!(path.join("notes.md").is_file());
}

#[cfg(unix)]
#[test]
fn skills_remove_reports_the_linked_directory_it_removed() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    let dotfiles = directory.path().join("dotfiles").join(workbay().name);
    fs::create_dir_all(&dotfiles).expect("creates the target directory");
    fs::write(dotfiles.join("SKILL.md"), workbay().stub()).expect("writes the target");

    let skill_directory = store.join("skills").join(workbay().name);
    fs::create_dir_all(skill_directory.parent().expect("has a parent"))
        .expect("creates the skills directory");
    symlink(&dotfiles, &skill_directory).expect("creates the directory link");

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "remove", "--dir", store_arg],
    ));

    let other = agent::Skill::find("working-in-a-bay").expect("the conduct skill is bundled");
    assert_eq!(
        stdout,
        format!(
            "✓ Removed {} skill {} at ~/store/skills/{}\n{} skill is not installed under ~/store\n",
            workbay().name,
            workbay().revision(),
            workbay().name,
            other.name
        )
    );
    assert_eq!(
        fs::read_to_string(dotfiles.join("SKILL.md")).expect("reads the target"),
        workbay().stub()
    );

    symlink(&dotfiles, &skill_directory).expect("creates the directory link again");
    let stdout = success(&run_in(
        directory.path(),
        &["skills", "remove", "--dir", store_arg, "--json"],
    ));
    let removed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(
        removed[0]["path"],
        serde_json::json!(skill_directory.to_string_lossy())
    );
    assert_eq!(removed[0]["removed"], serde_json::json!(true));
}

#[test]
fn skills_remove_deletes_an_unrecognised_file_with_force() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let path = write_stub_at(&store, "different");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
            "--force",
        ],
    ));

    assert_eq!(stdout, remove_output("~/store", Some(("workbay", None))));
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn skills_remove_unlinks_a_symlinked_stub() {
    use std::os::unix::fs::symlink;

    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let target = directory.path().join("dotfiles").join("SKILL.md");
    fs::create_dir_all(target.parent().expect("has a parent")).expect("creates the target");
    fs::write(&target, workbay().stub()).expect("writes the target");

    let path = store.join("skills").join(workbay().name).join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    symlink(&target, &path).expect("creates the symlink");

    let stdout = success(&run_in(
        directory.path(),
        &[
            "skills",
            "remove",
            "--dir",
            store.to_str().expect("a UTF-8 path"),
        ],
    ));

    assert_eq!(
        stdout,
        remove_output("~/store", Some(("workbay", Some(workbay().revision()))))
    );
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
fn skills_remove_prints_json() {
    let directory = TempDir::new().expect("temp dir");
    let store = directory.path().join("store");
    let store_arg = store.to_str().expect("a UTF-8 path");
    write_stub_at(&store, workbay().stub());

    let stdout = success(&run_in(
        directory.path(),
        &["skills", "remove", "--dir", store_arg, "--json"],
    ));
    let removed: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(removed[0]["name"], serde_json::json!("workbay"));
    assert_eq!(
        removed[0]["revision"],
        serde_json::json!(workbay().revision())
    );
    assert_eq!(
        removed[0]["path"],
        serde_json::json!(skill_path(store_arg, workbay()))
    );
    assert_eq!(removed[0]["removed"], serde_json::json!(true));
    assert!(removed[0].get("changed").is_none(), "{removed}");
    assert_eq!(removed[1]["removed"], serde_json::json!(false));
    assert!(removed[1]["revision"].is_null(), "{removed}");
}

#[test]
fn skills_install_uses_the_home_directory_by_default() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["skills", "install"]));

    assert_eq!(stdout, install_output("~/.agents", true));
    assert!(
        directory
            .path()
            .join(".agents/skills/workbay/SKILL.md")
            .is_file()
    );
    assert!(
        directory
            .path()
            .join(".agents/skills/working-in-a-bay/SKILL.md")
            .is_file()
    );

    success(&run_in(directory.path(), &["create", "fix-retry"]));
}

#[test]
fn skills_install_rejects_a_relative_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_from(
        directory.path(),
        directory.path(),
        &["skills", "install", "--dir", "store"],
    ));

    assert_eq!(stderr, "bay: --dir must be an absolute path: store\n");
    assert!(
        !directory.path().join("store").exists(),
        "a relative skill directory was written"
    );
}

#[test]
fn skills_install_requires_home_for_the_default_directory() {
    let directory = TempDir::new().expect("temp dir");

    let stderr = failure(&run_without_home(directory.path(), &["skills", "install"]));

    assert_eq!(
        stderr,
        "bay: the skill store uses ~ but HOME is not set to an absolute path\n"
    );
}

#[test]
fn prune_removes_archived_bays_older_than_thirty_days_by_default() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let recent = write_archived_bay(directory.path(), "recent-bay", &timestamp_days_ago(10));
    let old_entry = old
        .file_name()
        .expect("an archive entry name")
        .to_string_lossy()
        .into_owned();

    let stdout = success(&run_in(directory.path(), &["prune"]));

    assert_eq!(
        stdout,
        format!(
            "✓ Pruned archived bay old-bay at ~/workbays/.archive/{old_entry}\nPruned 1 archived bay older than 30 days from ~/workbays/.archive\n"
        )
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(recent.exists(), "the recent archive entry was removed");
}

#[test]
fn prune_uses_the_configured_retention_days() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\narchive_retention_days = 5\n",
            workbays_root(directory.path()).display()
        ),
    );
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(10));
    let recent = write_archived_bay(directory.path(), "recent-bay", &timestamp_days_ago(2));

    let stdout = success(&run_in(directory.path(), &["prune"]));

    assert!(stdout.contains("older than 5 days from ~/workbays/.archive"));
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(recent.exists(), "the recent archive entry was removed");
}

#[test]
fn prune_days_overrides_the_configured_retention_for_one_run() {
    let directory = TempDir::new().expect("temp dir");
    write_config(
        directory.path(),
        &format!(
            "workbays_root = \"{}\"\narchive_retention_days = 5\n",
            workbays_root(directory.path()).display()
        ),
    );
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(10));

    let stdout = success(&run_in(directory.path(), &["prune", "--days", "30"]));
    assert_eq!(
        stdout,
        "No archived bays older than 30 days in ~/workbays/.archive\n"
    );
    assert!(old.exists(), "a bay inside the override was removed");

    let stdout = success(&run_in(directory.path(), &["prune", "--days", "5"]));
    assert!(stdout.contains("Pruned 1 archived bay older than 5 days"));
    assert!(!old.exists(), "the old archive entry was left behind");
}

#[test]
fn prune_dry_run_reports_the_candidates_without_changing_anything() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let old_entry = old
        .file_name()
        .expect("an archive entry name")
        .to_string_lossy()
        .into_owned();
    let before = snapshot(directory.path());

    let stdout = success(&run_in(directory.path(), &["prune", "--dry-run"]));

    assert_eq!(
        stdout,
        format!(
            "Would prune archived bay old-bay at ~/workbays/.archive/{old_entry}\nWould prune 1 archived bay older than 30 days from ~/workbays/.archive\n"
        )
    );
    assert!(old.exists(), "the dry run removed the archive entry");
    assert_eq!(
        before,
        snapshot(directory.path()),
        "the dry run changed the filesystem"
    );
}

#[test]
fn prune_json_reports_the_run_and_the_selected_bays() {
    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let old = write_archived_bay(directory.path(), "old-bay", &archived_at);

    let stdout = success(&run_in(directory.path(), &["prune", "--dry-run", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value["dry_run"], serde_json::json!(true));
    assert_eq!(value["days"], serde_json::json!(30));
    let cutoff = value["cutoff"].as_str().expect("cutoff is a string");
    let parsed: jiff::Timestamp = cutoff.parse().expect("cutoff is a timestamp");
    assert_eq!(parsed.to_string(), cutoff);
    assert_eq!(
        value["archive"],
        serde_json::json!(workbays_root(directory.path()).join(".archive"))
    );
    assert_eq!(
        value["bays"],
        serde_json::json!([{
            "path": old,
            "version": 1,
            "slug": "old-bay",
            "created_at": "2026-01-01T00:00:00Z",
            "archived_at": archived_at,
        }])
    );
    assert_eq!(value["warnings"], serde_json::json!([]));
    assert!(old.exists(), "the dry run removed the archive entry");
}

#[test]
fn prune_requires_a_positive_number_of_days() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));

    let stderr = failure(&run_in(directory.path(), &["prune", "--days", "0"]));

    assert!(
        stderr.contains("number of days must be greater than zero"),
        "unexpected stderr: {stderr}"
    );
    assert!(old.exists(), "the refused run removed an archive entry");
}

#[test]
fn prune_rejects_a_negative_number_of_days() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));

    let stderr = failure(&run_in(directory.path(), &["prune", "--days=-1"]));

    assert!(
        stderr.contains("not a whole number of days"),
        "unexpected stderr: {stderr}"
    );
    assert!(old.exists(), "the refused run removed an archive entry");
}

#[test]
fn prune_warns_about_a_manifest_version_before_removing_it() {
    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let entry_name = format!("{}-old-bay", archive_stamp(&archived_at));
    let manifest = format!(
        "{{\"version\": 99, \"created_at\": \"2026-01-01T00:00:00Z\", \"archived_at\": \"{archived_at}\"}}"
    );
    let old = write_archived_entry(directory.path(), &entry_name, Some(&manifest));

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["prune"]));

    assert!(
        stdout.contains("✓ Pruned archived bay old-bay"),
        "unexpected stdout: {stdout}"
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(
        stderr.contains("manifest version 99") && stderr.contains("understands version 1"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn prune_json_reports_a_real_run_and_its_warnings() {
    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let old = write_archived_bay(directory.path(), "old-bay", &archived_at);
    let no_date = write_archived_entry(
        directory.path(),
        "20200101T000000Z-no-date",
        Some(r#"{"version": 1, "created_at": "2026-01-01T00:00:00Z"}"#),
    );

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["prune", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is not JSON");

    assert_eq!(value["dry_run"], serde_json::json!(false));
    assert_eq!(value["days"], serde_json::json!(30));
    assert_eq!(
        value["bays"],
        serde_json::json!([{
            "path": old,
            "version": 1,
            "slug": "old-bay",
            "created_at": "2026-01-01T00:00:00Z",
            "archived_at": archived_at,
        }])
    );
    assert_eq!(value["warnings"].as_array().map(Vec::len), Some(1));
    assert!(
        value["warnings"][0]
            .as_str()
            .expect("a warning")
            .contains("records no archive date"),
        "unexpected warnings: {}",
        value["warnings"]
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(no_date.exists(), "the undated entry was removed");
    assert!(
        stderr.contains("records no archive date"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn prune_rejects_a_zero_configured_retention() {
    let directory = TempDir::new().expect("temp dir");
    write_config(directory.path(), "archive_retention_days = 0\n");

    let stderr = failure(&run_in(directory.path(), &["prune"]));

    assert_eq!(
        stderr,
        "bay: archive_retention_days must be a positive number of days\n"
    );
}

#[test]
fn prune_reports_a_missing_archive_as_empty_without_creating_it() {
    let directory = TempDir::new().expect("temp dir");

    let stdout = success(&run_in(directory.path(), &["prune"]));

    assert_eq!(
        stdout,
        "No archived bays older than 30 days in ~/workbays/.archive\n"
    );
    assert!(!workbays_root(directory.path()).join(".archive").exists());
}

#[test]
fn prune_only_removes_bays_and_reports_what_it_cannot_use() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let no_date = write_archived_entry(
        directory.path(),
        "20200101T000000Z-no-date",
        Some(r#"{"version": 1, "created_at": "2026-01-01T00:00:00Z"}"#),
    );
    let corrupt = write_archived_entry(
        directory.path(),
        "20200101T000000Z-corrupt",
        Some("not json"),
    );
    let not_a_bay = write_archived_entry(directory.path(), "not-a-bay", None);

    let (stdout, stderr) = success_reporting(&run_in(directory.path(), &["prune"]));

    assert!(
        stdout.contains("✓ Pruned archived bay old-bay")
            && stdout.contains("Pruned 1 archived bay older than 30 days"),
        "unexpected stdout: {stdout}"
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(no_date.exists(), "the undated entry was removed");
    assert!(corrupt.exists(), "the corrupt-manifest entry was removed");
    assert!(not_a_bay.exists(), "the non-bay directory was removed");
    assert!(
        stderr.contains("warning:") && stderr.contains("records no archive date"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("parsing manifest"),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains("no workbay.json manifest"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn prune_warns_when_the_shell_is_inside_a_candidate() {
    let directory = TempDir::new().expect("temp dir");
    let old = write_archived_bay(directory.path(), "old-bay", &timestamp_days_ago(40));
    let inside = old.join("project").join("src");
    fs::create_dir_all(&inside).expect("creates a directory inside the archived bay");

    let (stdout, stderr) = success_reporting(&run_from(directory.path(), &inside, &["prune"]));

    assert!(
        stdout.contains("✓ Pruned archived bay old-bay"),
        "unexpected stdout: {stdout}"
    );
    assert!(!old.exists(), "the old archive entry was left behind");
    assert!(
        stderr.contains("warning: the working directory is inside archived bay old-bay at")
            && stderr.contains("pruning removes the directory the shell holds"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn prune_aborts_when_it_cannot_remove_an_archived_bay() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDir::new().expect("temp dir");
    let archived_at = timestamp_days_ago(40);
    let first = write_archived_bay(directory.path(), "first-bay", &archived_at);
    let second = write_archived_bay(directory.path(), "second-bay", &archived_at);
    let first_entry = first
        .file_name()
        .expect("an archive entry name")
        .to_string_lossy()
        .into_owned();
    fs::set_permissions(&second, fs::Permissions::from_mode(0o555))
        .expect("makes the second archived bay read-only");

    // A process that bypasses the permission, which includes root, would remove
    // the read-only directory too, so the test would fail for an unrelated reason.
    let probe = second.join("probe");
    if fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok()
    {
        let _ = fs::remove_file(&probe);
        fs::set_permissions(&second, fs::Permissions::from_mode(0o755))
            .expect("restores write permission");
        eprintln!("skipping: this process can write into a read-only directory");
        return;
    }

    let stderr = failure(&run_in(directory.path(), &["prune"]));

    fs::set_permissions(&second, fs::Permissions::from_mode(0o755))
        .expect("restores write permission");
    assert!(!first.exists(), "the first archive entry was left behind");
    assert!(second.exists(), "the failing archive entry was removed");
    assert!(
        stderr.contains(&format!("removing archived bay {}", second.display())),
        "unexpected stderr: {stderr}"
    );
    assert!(
        stderr.contains(&format!("removed before the failure: {first_entry}")),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn config_init_documents_archive_retention() {
    let directory = TempDir::new().expect("temp dir");
    let path = config_path(directory.path());

    success(&run_in(directory.path(), &["config", "init"]));

    let seeded = fs::read_to_string(&path).expect("config file was not created");
    assert!(
        seeded.contains("# archive_retention_days = 30\n"),
        "unexpected seeded content: {seeded}"
    );
    assert!(
        seeded.contains("How many days bay prune keeps archived bays"),
        "the seeded file does not explain the setting: {seeded}"
    );
}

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
