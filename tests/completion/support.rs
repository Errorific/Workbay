use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The binary under test, whose directory is what a shell integration finds on
/// `PATH`.
pub(crate) fn bay_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_bay"))
}

/// A `bay` command with its configuration, home, and locale isolated, and no
/// directive file, so a run is never given one by the environment it inherits.
pub(crate) fn bay_command(directory: &Path) -> Command {
    let mut command = Command::new(bay_binary());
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

/// Asserts the command succeeded and returns its standard output.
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

pub(crate) fn config_path(directory: &Path) -> PathBuf {
    directory.join("workbay").join("config.toml")
}

pub(crate) fn workbays_root(directory: &Path) -> PathBuf {
    directory.join("workbays")
}

pub(crate) fn write_config(directory: &Path, text: &str) {
    let path = config_path(directory);
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(&path, text).expect("writes file");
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

/// Creates a bay through the command, so completion reads a bay the same way
/// every other command would.
pub(crate) fn create_bay(directory: &Path, name: &str) {
    success(&run_in(directory, &["create", name]));
}

/// Creates a bay and closes it again, returning the archive entry's name.
pub(crate) fn archived_bay(directory: &Path, name: &str) -> String {
    create_bay(directory, name);
    success(&run_in(directory, &["close", "--bay", name]));

    let archive = workbays_root(directory).join(".archive");
    let suffix = format!("-{name}");
    fs::read_dir(&archive)
        .expect("reads the archive")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .find(|entry| entry == name || entry.ends_with(&suffix))
        .unwrap_or_else(|| panic!("no archive entry for {name}"))
}

/// Creates a repository in `path`, for a library to hold.
/// Runs `git` in `directory` with a configuration and identity the test owns.
pub(crate) fn git_in(directory: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", directory.join(".gitconfig-unused"))
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("LC_ALL", "C")
        .output()
        .expect("failed to run git");

    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Creates a repository in `path`, with one commit so a worktree can be added
/// to it, for a library to hold.
pub(crate) fn create_repo(path: &Path) {
    fs::create_dir_all(path).expect("creates the repository directory");
    git_in(path, &["init", "--initial-branch=main"]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    git_in(path, &["add", "README.md"]);
    git_in(path, &["commit", "-m", "initial"]);
}

/// Runs a completion request the way zsh's registration does: the words of the
/// command line, including the command name, with the index of the word being
/// completed as the last one. Returns the raw output, one candidate per line.
pub(crate) fn complete_lines(directory: &Path, words: &[&str]) -> Vec<String> {
    let index = words.len() - 1;
    let output = bay_command(directory)
        .env("COMPLETE", "zsh")
        .env("_CLAP_COMPLETE_INDEX", index.to_string())
        .arg("--")
        .args(words)
        .output()
        .expect("failed to run bay");

    success(&output).lines().map(str::to_owned).collect()
}

/// The candidate values offered for the word being completed.
///
/// The help text after `:` is dropped, and so are options: an empty word offers
/// every flag the command takes as well as its values, and these assertions are
/// about the values. A value starting with `-` would be hidden here, so a test
/// that has to see everything uses [`complete_lines`] instead.
pub(crate) fn complete(directory: &Path, words: &[&str]) -> Vec<String> {
    let values: Vec<String> = complete_lines(directory, words)
        .into_iter()
        .filter(|line| !line.starts_with('-'))
        .collect();
    candidate_values(values)
}

/// The value of each candidate line, with the help text after `:` removed.
pub(crate) fn candidate_values(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| match line.split_once(':') {
            Some((value, _)) => value.to_owned(),
            None => line,
        })
        .collect()
}

/// The `PATH` a test shell runs with, so the integration finds the binary under
/// test rather than one installed on the machine.
pub(crate) fn test_path() -> String {
    let binary = bay_binary();
    let directory = binary.parent().expect("the binary has a directory");
    let existing = std::env::var("PATH").unwrap_or_default();
    format!("{}:{existing}", directory.display())
}

/// Runs a script in a shell started without the user's startup files, pointed
/// at a bay configuration the test owns.
pub(crate) fn run_in_zsh(directory: &Path, script: &str) -> Output {
    Command::new("zsh")
        .arg("-f")
        .arg("-c")
        .arg(script)
        .current_dir(directory)
        .env("HOME", directory)
        .env("XDG_CONFIG_HOME", directory)
        .env("PATH", test_path())
        .env("LC_ALL", "C")
        .output()
        .expect("failed to run zsh")
}

/// A `bay` that records the directive file it was given, writes `target` into
/// it, and exits with `status`.
///
/// No real command writes a directive and then fails, so the wrapper's
/// `always` block needs one that does: this stands in for a command that moved
/// the shell and then reported a failure.
pub(crate) fn directive_stub(directory: &Path, target: &Path, status: u8) -> (PathBuf, PathBuf) {
    let stub = directory.join("stub");
    let recorded = directory.join("recorded");
    fs::create_dir_all(&stub).expect("creates a directory");

    let command = stub.join("bay");
    fs::write(
        &command,
        format!(
            "#!/bin/sh\nprintf '%s' \"$BAY_DIRECTIVE_FILE\" > '{}'\nprintf '%s' '{}' > \"$BAY_DIRECTIVE_FILE\"\nexit {status}\n",
            recorded.display(),
            target.display()
        ),
    )
    .expect("writes the command");
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755))
        .expect("makes the command executable");

    (stub, recorded)
}

/// Whether a shell that can run the integration is installed.
///
/// The integration is zsh script, so its tests need zsh. A machine without one
/// skips them and says so. CI installs zsh, so its absence there is a broken
/// install rather than a reason for those tests to pass silently.
pub(crate) fn have_zsh() -> bool {
    let present = Command::new("zsh")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());

    if !present {
        let on_ci = std::env::var_os("CI")
            .is_some_and(|value| !matches!(value.to_str(), Some("0" | "false")));
        assert!(
            !on_ci,
            "zsh is not installed, and CI is supposed to provide it"
        );
        eprintln!("skipping: zsh is not installed");
    }

    present
}
