use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

use workbay::agent;

/// A `bay` command with its configuration, home, and locale isolated, and no
/// directive file, so a run is never given one by the environment it inherits.
pub(crate) fn bay_command(directory: &Path) -> Command {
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
pub(crate) fn run_in(directory: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

/// Runs `bay` with its configuration and home directory pointed at
/// `directory`, inside `working`, so a command that targets a bay by the
/// working directory sees the one the test intends.
pub(crate) fn run_from(directory: &Path, working: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .current_dir(working)
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

/// Runs `bay` with an absolute `XDG_CONFIG_HOME` and no home directory,
/// inside `directory`, so a path that is wrongly treated as relative is
/// visible.
pub(crate) fn run_without_home(directory: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .current_dir(directory)
        .env_remove("HOME")
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

pub(crate) fn config_path(directory: &Path) -> PathBuf {
    directory.join("workbay").join("config.toml")
}

pub(crate) fn workbays_root(directory: &Path) -> PathBuf {
    directory.join("workbays")
}

pub(crate) fn write_config(directory: &Path, text: &str) {
    let path = config_path(directory);
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(path, text).expect("writes file");
}

/// The file the shell integration creates for a run, which is where a command
/// writes the directory it wants the shell to change into.
pub(crate) fn directive_file(directory: &Path) -> PathBuf {
    let path = directory.join("directive");
    fs::write(&path, "").expect("creates the file the wrapper makes");
    path
}

/// The directory a command wrote into the directive file.
pub(crate) fn directive_target(path: &Path) -> PathBuf {
    PathBuf::from(fs::read_to_string(path).expect("reads the directive"))
}

/// A git command isolated from the user's configuration and identity.
pub(crate) fn git_command(directory: &Path) -> Command {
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
pub(crate) fn git_in(directory: &Path, arguments: &[&str]) {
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
pub(crate) fn create_repo(path: &Path) {
    create_repo_on(path, "main");
}

/// Creates a repository with one commit on `branch`, for a clone to read.
pub(crate) fn create_repo_on(path: &Path, branch: &str) {
    fs::create_dir_all(path).expect("creates the repository directory");
    let initial_branch = format!("--initial-branch={branch}");
    git_in(path, &["init", &initial_branch]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    git_in(path, &["add", "README.md"]);
    git_in(path, &["commit", "-m", "initial"]);
}

/// Creates a repository with one commit on `main` and an `origin` remote.
pub(crate) fn create_repo_with_origin(path: &Path, url: &str) {
    create_repo(path);
    git_in(path, &["remote", "add", "origin", url]);
}

/// Writes a configuration that puts bays under `directory` and searches
/// `libraries` for projects, in the order given.
pub(crate) fn write_library_config(directory: &Path, libraries: &[&Path]) {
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
pub(crate) fn git_stdout(directory: &Path, arguments: &[&str]) -> String {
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
pub(crate) fn rewrite_url(directory: &Path, url: &str, source: &Path) -> PathBuf {
    let path = directory.join("gitconfig");
    fs::write(
        &path,
        format!("[url \"{}\"]\n\tinsteadOf = {url}\n", source.display()),
    )
    .expect("writes the git configuration");

    path
}

/// Runs `bay` with git's global configuration replaced by `git_config`.
pub(crate) fn run_with_git_config(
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

pub(crate) fn success(output: &Output) -> String {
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

pub(crate) fn failure(output: &Output) -> String {
    assert!(!output.status.success(), "bay unexpectedly succeeded");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8")
}

/// Asserts that an update report has one line for each expected project in
/// any completion order, followed by the expected summary line.
pub(crate) fn assert_update_report(stdout: &str, expected_lines: &[&str], summary: &str) {
    let mut lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.pop(),
        Some(summary),
        "unexpected update summary: {stdout}"
    );
    let mut expected = expected_lines.to_vec();
    expected.sort_unstable();
    lines.sort_unstable();
    assert_eq!(lines, expected, "unexpected update lines: {stdout}");
}

/// Asserts the command succeeded and returns its stdout and stderr.
///
/// Used where a command reports something on stderr, such as a warning about
/// an added project's remote or a manifest from a later version.
pub(crate) fn success_reporting(output: &Output) -> (String, String) {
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
pub(crate) const CLOSE_LEFT_BEHIND_WARNING: &str = "warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it\n";

/// The start of the warning `bay create` prints when it created the bay but the
/// shell did not move, for the bay these tests create.
pub(crate) const CREATE_NOT_MOVED_WARNING: &str = "warning: created bay fix-retry at ~/workbays/fix-retry, but the shell did not change directory: ";

/// The start of the warning `bay restore` prints when it restored the bay but
/// the shell did not move, for the bay these tests restore.
pub(crate) const RESTORE_NOT_MOVED_WARNING: &str = "warning: restored bay fix-retry to ~/workbays/fix-retry, but the shell did not change directory: ";

/// The warning `bay restore` prints when it renamed the archive entry the shell
/// was standing in and the shell did not follow it.
pub(crate) const RESTORE_LEFT_BEHIND_WARNING: &str = "warning: the working directory was inside the archived bay, so it no longer exists; run cd ~/workbays/fix-retry to follow it\n";

/// A JSON record with its creation time replaced.
///
/// Two creates of the same bay are a second apart or less, so their records are
/// the same text apart from the time, which the clock alone decides.
pub(crate) fn without_created_at(record: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(record).expect("stdout is not JSON");
    let created_at = value["created_at"]
        .as_str()
        .expect("created_at is a string");
    record.replace(created_at, "CREATED_AT")
}

/// Reads a string field from the manifest a bay was created with.
pub(crate) fn manifest_field(bay: &Path, field: &str) -> String {
    let text = fs::read_to_string(bay.join("workbay.json")).expect("reads the manifest");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parses the manifest");

    value[field].as_str().expect("a string field").to_owned()
}

/// Every entry below `directory`, with its size and modification time.
///
/// A command that changes nothing leaves this unchanged, which is how a test
/// can tell that `bay status` writes nothing rather than assuming it.
pub(crate) fn snapshot(directory: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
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
pub(crate) fn create_bare_repo(path: &Path) {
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
pub(crate) fn add_project(directory: &Path, name: &str) -> PathBuf {
    let remote = directory.join(format!("{name}-remote.git"));
    create_bare_repo(&remote);

    let source = directory.join("src").join(name);
    create_repo_with_origin(&source, remote.to_str().expect("the path is UTF-8"));
    git_in(&source, &["push", "--quiet", "origin", "main"]);

    remote
}

/// Creates a checkout in `library` with its own bare `origin`, returning the
/// bare repository. `remote_name` keeps repositories apart across libraries.
pub(crate) fn add_project_to_library(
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
pub(crate) fn commit_file(repository: &Path, file: &str, content: &str, message: &str) {
    fs::write(repository.join(file), content).expect("writes a file");
    git_in(repository, &["add", file]);
    git_in(repository, &["commit", "--quiet", "-m", message]);
}

/// Clones `remote` into a directory under `directory`.
pub(crate) fn clone_remote(directory: &Path, remote: &Path, name: &str) -> PathBuf {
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
pub(crate) fn advance_remote(
    directory: &Path,
    remote: &Path,
    clone_name: &str,
    file: &str,
    content: &str,
) {
    let clone = clone_remote(directory, remote, clone_name);
    commit_file(&clone, file, content, &format!("add {file}"));
    git_in(&clone, &["push", "--quiet", "origin", "main"]);
}

/// A bay holding one project whose `origin` is a bare repository on disk, so a
/// test can push and fetch without a network.
///
/// Returns the bay, the project's directory, and the bare repository.
pub(crate) fn bay_with_project(directory: &Path) -> (PathBuf, PathBuf, PathBuf) {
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
pub(crate) fn squash_merge_upstream(directory: &Path, project: &Path, remote: &Path, branch: &str) {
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

/// A bay holding one project copied from a library checkout with no `origin`,
/// so the project's only remote is the `local` one pointing at that checkout.
pub(crate) fn bay_with_local_only_project(directory: &Path) -> (PathBuf, PathBuf) {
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

/// The archive date as it appears in an archived bay's directory name: the
/// recorded timestamp with its punctuation removed.
pub(crate) fn archive_stamp(archived_at: &str) -> String {
    archived_at.replace(['-', ':'], "")
}

/// The one bay in the archive, which these tests close a single bay into.
pub(crate) fn only_archived(directory: &Path) -> PathBuf {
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
pub(crate) fn close_not_moved_warning(directory: &Path, reason: &str) -> String {
    let archived = only_archived(directory);
    format!(
        "warning: archived bay fix-retry at ~/workbays/.archive/{}, but the shell did not change directory: {reason}\n",
        archived.file_name().expect("a name").to_string_lossy()
    )
}

/// Creates a bay and closes it again, returning the archive entry's name.
pub(crate) fn archived_bay(directory: &Path) -> String {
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
pub(crate) fn timestamp_days_ago(days: i64) -> String {
    let now = jiff::Timestamp::now();
    let at = jiff::Timestamp::from_second(now.as_second() - days * 86_400).expect("timestamp");

    at.to_string()
}

/// The manifest of an archived bay with the chosen creation and archive dates.
pub(crate) fn archived_manifest(archived_at: &str) -> String {
    format!(
        "{{\"version\": 1, \"created_at\": \"2026-01-01T00:00:00Z\", \"archived_at\": \"{archived_at}\"}}"
    )
}

/// Writes a directory in the archive with the manifest text, when given.
pub(crate) fn write_archived_entry(
    directory: &Path,
    entry_name: &str,
    manifest: Option<&str>,
) -> PathBuf {
    let path = workbays_root(directory).join(".archive").join(entry_name);
    fs::create_dir_all(&path).expect("creates the archive entry");
    if let Some(manifest) = manifest {
        fs::write(path.join("workbay.json"), manifest).expect("writes the manifest");
    }
    path
}

/// Writes an archived bay with the chosen live slug and archive date.
pub(crate) fn write_archived_bay(directory: &Path, slug: &str, archived_at: &str) -> PathBuf {
    let entry_name = format!("{}-{slug}", archive_stamp(archived_at));
    let manifest = archived_manifest(archived_at);
    write_archived_entry(directory, &entry_name, Some(&manifest))
}

/// The bundled workbay skill.
pub(crate) fn workbay() -> &'static agent::Skill {
    agent::Skill::find("workbay").expect("the workbay skill is bundled")
}

/// The bundled stub with its revision replaced.
pub(crate) fn stub_with_revision(revision: &str) -> String {
    workbay().stub().replace(
        &format!("version: \"{}\"", workbay().revision()),
        &format!("version: \"{revision}\""),
    )
}

/// Writes a file at the bundled workbay skill's path in a skill store.
pub(crate) fn write_stub_at(root: &Path, content: &str) -> PathBuf {
    let path = root.join("skills").join("workbay").join("SKILL.md");
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    fs::write(&path, content).expect("writes the skill");
    path
}

pub(crate) fn skill_path(store: &str, skill: &agent::Skill) -> String {
    format!("{store}/skills/{}/SKILL.md", skill.name)
}

/// One block of `bay skills status` output.
pub(crate) fn status_block(skill: &agent::Skill, detail: &str) -> String {
    format!("{}\n  {detail}\n", skill.name)
}

/// The output `bay skills status` prints when `workbay` is described by
/// `detail` and no other skill is installed.
pub(crate) fn status_output(store: &str, detail: &str) -> String {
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
pub(crate) fn catalog_output() -> String {
    let blocks: Vec<String> = agent::Skill::all()
        .iter()
        .map(|skill| format!("{}\n  {}", skill.name, skill.description()))
        .collect();

    blocks.join("\n\n") + "\n"
}

/// The output `bay skills install` prints for every bundled skill.
pub(crate) fn install_output(store: &str, changed: bool) -> String {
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
pub(crate) fn update_output(store: &str, installed: Option<(&str, bool)>) -> String {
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
pub(crate) fn remove_output(store: &str, removed: Option<(&str, Option<u64>)>) -> String {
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
