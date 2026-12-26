//! Tests for shell completion, the shell integration `bay shell init` prints,
//! and the commands that move the shell.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The binary under test, whose directory is what a shell integration finds on
/// `PATH`.
fn bay_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_bay"))
}

/// A `bay` command with its configuration, home, and locale isolated, and no
/// directive file, so a run is never given one by the environment it inherits.
fn bay_command(directory: &Path) -> Command {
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
fn run_in(directory: &Path, arguments: &[&str]) -> Output {
    bay_command(directory)
        .args(arguments)
        .output()
        .expect("failed to run bay")
}

/// Asserts the command succeeded and returns its standard output.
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

fn config_path(directory: &Path) -> PathBuf {
    directory.join("workbay").join("config.toml")
}

fn workbays_root(directory: &Path) -> PathBuf {
    directory.join("workbays")
}

fn write_config(directory: &Path, text: &str) {
    let path = config_path(directory);
    fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
    fs::write(&path, text).expect("writes file");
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

/// Creates a bay through the command, so completion reads a bay the same way
/// every other command would.
fn create_bay(directory: &Path, name: &str) {
    success(&run_in(directory, &["create", name]));
}

/// Creates a bay and closes it again, returning the archive entry's name.
fn archived_bay(directory: &Path, name: &str) -> String {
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
fn git_in(directory: &Path, arguments: &[&str]) {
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
fn create_repo(path: &Path) {
    fs::create_dir_all(path).expect("creates the repository directory");
    git_in(path, &["init", "--initial-branch=main"]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    git_in(path, &["add", "README.md"]);
    git_in(path, &["commit", "-m", "initial"]);
}

/// Runs a completion request the way zsh's registration does: the words of the
/// command line, including the command name, with the index of the word being
/// completed as the last one. Returns the raw output, one candidate per line.
fn complete_lines(directory: &Path, words: &[&str]) -> Vec<String> {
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
fn complete(directory: &Path, words: &[&str]) -> Vec<String> {
    let values: Vec<String> = complete_lines(directory, words)
        .into_iter()
        .filter(|line| !line.starts_with('-'))
        .collect();
    candidate_values(values)
}

/// The value of each candidate line, with the help text after `:` removed.
fn candidate_values(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| match line.split_once(':') {
            Some((value, _)) => value.to_owned(),
            None => line,
        })
        .collect()
}

#[test]
fn status_completes_bay_names() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    create_bay(directory.path(), "beta");

    assert_eq!(
        complete(directory.path(), &["bay", "status", "--bay", "a"]),
        ["alpha"]
    );

    // An empty word after the command offers the flags in clap's order. Only
    // the values are compared, so clap's own wording is not pinned here, but a
    // flag that is lost, reordered, or turned into a bay name still shows up.
    let values = candidate_values(complete_lines(directory.path(), &["bay", "status", ""]));
    assert_eq!(values, ["--bay", "--json", "--help"]);
}

#[test]
fn close_completes_bay_names() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    assert_eq!(
        complete(directory.path(), &["bay", "close", "--bay", "a"]),
        ["alpha"]
    );
}

#[test]
fn positional_bay_names_are_not_completed() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    assert!(complete(directory.path(), &["bay", "status", "a"]).is_empty());
    assert!(complete(directory.path(), &["bay", "close", "a"]).is_empty());
    assert!(complete(directory.path(), &["bay", "add", "rocket", "a"]).is_empty());
}

#[test]
fn cd_completes_bay_names() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    create_bay(directory.path(), "beta");

    assert_eq!(complete(directory.path(), &["bay", "cd", "a"]), ["alpha"]);
}

#[test]
fn create_completes_nothing() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    assert!(complete(directory.path(), &["bay", "create", "a"]).is_empty());
}

#[test]
fn shell_init_completes_the_supported_shells() {
    let directory = TempDir::new().expect("creates a temporary directory");

    assert_eq!(
        complete(directory.path(), &["bay", "shell", "init", "z"]),
        ["zsh"]
    );
}

#[test]
fn completion_does_not_create_the_workbays_root() {
    let directory = TempDir::new().expect("creates a temporary directory");

    // No configuration file and no bays: the default root below the home
    // directory does not exist, and completion must not create it.
    assert!(complete(directory.path(), &["bay", "status", "--bay", ""]).is_empty());
    assert!(
        !workbays_root(directory.path()).exists(),
        "completion created the workbays root"
    );
}

#[test]
fn a_configuration_that_cannot_be_loaded_offers_nothing() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    write_config(directory.path(), "workbays_root = [\n");

    // A configuration error is not a completion error: nothing is offered, and
    // [`complete_lines`] asserts the run printed nothing to stderr.
    assert!(complete(directory.path(), &["bay", "status", "--bay", ""]).is_empty());
}

#[test]
fn a_directory_that_is_not_a_bay_is_not_offered() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    fs::create_dir_all(workbays_root(directory.path()).join("stray")).expect("creates a directory");

    assert_eq!(
        complete(directory.path(), &["bay", "status", "--bay", ""]),
        ["alpha"]
    );
}

#[test]
fn add_completes_bay_names_for_the_bay_to_add_to() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    assert_eq!(
        complete(directory.path(), &["bay", "add", "rocket", "--bay", "a"]),
        ["alpha"]
    );
}

#[test]
fn add_completes_bay_names_before_the_target() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    assert_eq!(
        complete(directory.path(), &["bay", "add", "--bay", "a"]),
        ["alpha"]
    );
}

#[test]
fn add_completes_projects_in_the_libraries() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let library = directory.path().join("src");
    create_repo(&library.join("rocket"));
    create_repo(&library.join("rocket-lab"));
    fs::create_dir_all(library.join("not-a-checkout")).expect("creates a directory");
    write_library_config(directory.path(), &[&library]);

    assert_eq!(
        complete(directory.path(), &["bay", "add", "rocket"]),
        ["rocket", "rocket-lab"]
    );
}

#[test]
fn add_names_the_library_a_project_comes_from() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    create_repo(&first.join("rocket"));
    create_repo(&second.join("rocket"));
    create_repo(&second.join("engine"));
    write_library_config(directory.path(), &[&first, &second]);

    // A name in two libraries is offered once, from the library `bay add`
    // reads first, which is the one whose path is shown beside it.
    let output = success(
        &bay_command(directory.path())
            .env("COMPLETE", "zsh")
            .env("_CLAP_COMPLETE_INDEX", "2")
            .args(["--", "bay", "add", "rocket"])
            .output()
            .expect("failed to run bay"),
    );
    assert_eq!(
        output.lines().collect::<Vec<_>>(),
        ["rocket:~/first", "engine:~/second"]
    );
}

#[test]
fn add_leaves_out_what_the_command_refuses() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let library = directory.path().join("src");
    create_repo(&library.join("rocket"));

    // A linked checkout and a linked worktree look like one through `.git`, and
    // `bay add` copies neither, so completion must not suggest them.
    std::os::unix::fs::symlink(library.join("rocket"), library.join("linked"))
        .expect("links a checkout");
    git_in(
        &library.join("rocket"),
        &[
            "worktree",
            "add",
            library.join("tree").to_str().expect("the path is UTF-8"),
        ],
    );
    write_library_config(directory.path(), &[&library]);

    assert_eq!(complete(directory.path(), &["bay", "add", ""]), ["rocket"]);
}

#[test]
fn add_offers_no_projects_when_the_word_is_already_a_url() {
    let directory = TempDir::new().expect("creates a temporary directory");
    let library = directory.path().join("src");
    create_repo(&library.join("rocket"));
    write_library_config(directory.path(), &[&library]);

    assert!(
        complete(
            directory.path(),
            &["bay", "add", "https://github.com/Errorific/Workbay"]
        )
        .is_empty()
    );
    assert!(
        complete(
            directory.path(),
            &["bay", "add", "git@github.com:Errorific/Workbay.git"]
        )
        .is_empty()
    );
    assert!(complete(directory.path(), &["bay", "add", "../rocket"]).is_empty());
}

#[test]
fn restore_completes_archived_names() {
    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    success(&run_in(directory.path(), &["close", "--bay", "alpha"]));

    // The name on disk is the name the command accepts, so the candidate has to
    // be exactly it: an inferred shape would accept a wrong archive date.
    let archive = workbays_root(directory.path()).join(".archive");
    let archived: Vec<String> = fs::read_dir(&archive)
        .expect("reads the archive")
        .map(|entry| {
            entry
                .expect("reads an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(archived.len(), 1, "expected one archived bay: {archived:?}");

    assert_eq!(
        complete(directory.path(), &["bay", "restore", ""]),
        archived
    );
}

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

/// The `PATH` a test shell runs with, so the integration finds the binary under
/// test rather than one installed on the machine.
fn test_path() -> String {
    let binary = bay_binary();
    let directory = binary.parent().expect("the binary has a directory");
    let existing = std::env::var("PATH").unwrap_or_default();
    format!("{}:{existing}", directory.display())
}

/// Runs a script in a shell started without the user's startup files, pointed
/// at a bay configuration the test owns.
fn run_in_zsh(directory: &Path, script: &str) -> Output {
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
fn directive_stub(directory: &Path, target: &Path, status: u8) -> (PathBuf, PathBuf) {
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
fn have_zsh() -> bool {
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

#[test]
fn loading_the_integration_before_the_completion_system_registers_nothing() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");

    // A startup file can evaluate the integration before it loads `compinit`.
    // The wrapper is still defined, no completion is registered, and nothing is
    // reported: this runs on every shell start.
    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
print -r -- "wrapper: ${+functions[bay]}"
print -r -- "completer: ${+functions[_clap_dynamic_completer_bay]}"
print -r -- "bound: ${_comps[bay]-none}"
"#,
    );

    let reported = success(&output);
    assert!(
        reported.contains("wrapper: 1"),
        "the integration defined no wrapper: {reported}"
    );
    assert!(
        reported.contains("completer: 0"),
        "a completer was registered without the completion system: {reported}"
    );
    assert!(
        reported.contains("bound: none"),
        "a completion was bound without the completion system: {reported}"
    );
}

#[test]
fn the_integration_registers_a_completer_with_the_completion_system() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");

    let output = run_in_zsh(
        directory.path(),
        r#"
autoload -Uz compinit
compinit -u -d "$HOME/.zcompdump"
eval "$(bay shell init zsh)"
print -r -- "completer: ${+functions[_clap_dynamic_completer_bay]}"
print -r -- "wrapper: ${+functions[bay]}"
print -r -- "bound: ${_comps[bay]-none}"
"#,
    );

    let reported = success(&output);
    assert!(
        reported.contains("completer: 1"),
        "the integration registered no completer: {reported}"
    );
    assert!(
        reported.contains("wrapper: 1"),
        "the integration defined no wrapper: {reported}"
    );
    assert!(
        reported.contains("bound: _clap_dynamic_completer_bay"),
        "the completer is not bound to the command: {reported}"
    );
}

#[test]
fn the_wrapper_runs_the_binary_and_reports_its_status() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
print -r -- "$(type -w bay)"
bay --version
bay status --bay alpha >/dev/null
print -r -- "found: $?"
bay status --bay missing >/dev/null 2>&1
print -r -- "missing: $?"
"#,
    );

    let reported = success(&output);
    assert!(
        reported.starts_with("bay: function\n"),
        "the integration does not define a wrapper: {reported}"
    );
    assert!(
        reported.contains(&format!("bay {}", env!("CARGO_PKG_VERSION"))),
        "unexpected version: {reported}"
    );
    assert!(
        reported.contains("found: 0"),
        "unexpected status: {reported}"
    );
    assert!(
        reported.contains("missing: 1"),
        "a failure was not reported as one: {reported}"
    );
}

#[test]
fn completion_through_the_wrapper_answers_the_shell() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");
    let shim = directory.path().join("shim");
    fs::create_dir_all(&shim).expect("creates a directory");

    // A `mktemp` that records being used. Completion runs on every TAB press,
    // and it must answer without reaching the temporary directory at all.
    let marker = directory.path().join("mktemp-was-called");
    let mktemp = shim.join("mktemp");
    fs::write(
        &mktemp,
        format!("#!/bin/sh\n: > '{}'\nexit 1\n", marker.display()),
    )
    .expect("writes the shim");
    fs::set_permissions(&mktemp, fs::Permissions::from_mode(0o755))
        .expect("makes the shim executable");

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' $path)
COMPLETE=zsh _CLAP_COMPLETE_INDEX=3 bay -- bay status --bay a
"#,
            shim.display()
        ),
    );

    assert_eq!(success(&output), "alpha");
    assert!(
        !marker.exists(),
        "completion made a temporary file for a directive"
    );
}

#[test]
fn the_wrapper_runs_without_a_temporary_file() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let shim = directory.path().join("shim");
    let stub = directory.path().join("stub");
    fs::create_dir_all(&shim).expect("creates a directory");
    fs::create_dir_all(&stub).expect("creates a directory");

    let mktemp = shim.join("mktemp");
    fs::write(
        &mktemp,
        "#!/bin/sh\necho 'mktemp: no temporary directory' >&2\nexit 1\n",
    )
    .expect("writes the shim");
    fs::set_permissions(&mktemp, fs::Permissions::from_mode(0o755))
        .expect("makes the shim executable");

    // The command records whether the wrapper exported a directive path at all,
    // and fails, so the test can see that it ran and that its status survives.
    let recorded = directory.path().join("recorded");
    let command = stub.join("bay");
    fs::write(
        &command,
        format!(
            "#!/bin/sh\nprintf '%s' \"${{BAY_DIRECTIVE_FILE+exported}}\" > '{}'\nexit 3\n",
            recorded.display()
        ),
    )
    .expect("writes the command");
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755))
        .expect("makes the command executable");

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' '{}' $path)
bay
print -r -- "status: $?"
"#,
            shim.display(),
            stub.display()
        ),
    );

    // `success` asserts stderr is empty, which is what proves the failed
    // `mktemp` was not allowed to print above the command's output.
    let reported = success(&output);
    assert!(recorded.exists(), "the command did not run: {reported}");
    assert_eq!(
        fs::read_to_string(&recorded).expect("reads the record"),
        "",
        "the wrapper exported an empty directive path"
    );
    assert!(
        reported.contains("status: 3"),
        "the command's status was lost: {reported}"
    );
}

#[test]
fn the_wrapper_changes_directory_when_a_command_asks_it_to() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let target = directory.path().join("target");
    fs::create_dir_all(&target).expect("creates a directory");

    // A command that writes a directory and fails, so the test covers the shell
    // moving, the status surviving, and the temporary file being cleaned up
    // whatever the status.
    let (stub, recorded) = directive_stub(directory.path(), &target, 3);

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' $path)
bay
print -r -- "status: $?"
print -r -- "directory: $PWD"
"#,
            stub.display()
        ),
    );

    let reported = success(&output);
    assert!(
        reported.contains("status: 3"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("directory: {}", target.display())),
        "the shell did not change directory: {reported}"
    );

    let directive = fs::read_to_string(&recorded).expect("reads the record");
    assert!(!directive.is_empty(), "the command was given no file");
    assert!(
        !Path::new(&directive).exists(),
        "the wrapper left the temporary file behind: {directive}"
    );
}

#[test]
fn the_wrapper_changes_directory_into_a_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    // The command the shell moves for has to be the real one: the wrapper's
    // stub tests cover its failure paths, and this covers the two halves of the
    // directive contract meeting. A bay that is not there is the failure a user
    // hits by mistyping, so the shell has to stay where it was.
    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
bay cd alpha
print -r -- "status: $?"
print -r -- "directory: $PWD"
bay cd missing
print -r -- "failed status: $?"
print -r -- "stayed: $PWD"
"#,
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let bay = workbays_root(directory.path()).join("alpha");
    assert!(
        reported.contains("status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("directory: {}", bay.display())),
        "the shell did not move into the bay: {reported}"
    );
    assert!(
        reported.contains("failed status: 1"),
        "a failed cd did not report a failure: {reported}"
    );
    assert!(
        reported.contains(&format!("stayed: {}", bay.display())),
        "a failed cd moved the shell: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!(
            "bay: no bay at {}\n",
            workbays_root(directory.path()).join("missing").display()
        ),
        "a failed cd did not report exactly why"
    );
}

#[test]
fn the_wrapper_moves_the_shell_into_a_created_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    // The configuration asks for the move, so the run that stays put proves
    // `--no-cd` overrides it, and the other two prove the flag and the
    // configuration ask for the same thing by different means.
    write_config(directory.path(), "cd_after_create = true\n");

    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
bay create alpha --cd
print -r -- "created status: $?"
print -r -- "moved: $PWD"
bay create beta --no-cd
print -r -- "stayed: $PWD"
bay create gamma
print -r -- "configured: $PWD"
"#,
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let root = workbays_root(directory.path());
    let moved = root.join("alpha");
    assert!(
        reported.contains("created status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("moved: {}", moved.display())),
        "the shell did not move into the created bay: {reported}"
    );
    assert!(
        reported.contains(&format!("stayed: {}", moved.display())),
        "a create that declined the move moved the shell anyway: {reported}"
    );
    assert!(
        reported.contains(&format!("configured: {}", root.join("gamma").display())),
        "the configured move did not happen: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a create that moved the shell warned anyway"
    );
}

#[test]
fn the_wrapper_moves_the_shell_into_a_restored_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    // The configuration asks for the move, so the run that stays put proves
    // `--no-cd` overrides it, and the other two prove the flag and the
    // configuration ask for the same thing by different means.
    write_config(directory.path(), "cd_after_restore = true\n");
    let alpha = archived_bay(directory.path(), "alpha");
    let beta = archived_bay(directory.path(), "beta");
    let gamma = archived_bay(directory.path(), "gamma");

    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
bay restore {alpha} --cd
print -r -- "restored status: $?"
print -r -- "moved: $PWD"
bay restore {beta} --no-cd
print -r -- "stayed: $PWD"
bay restore {gamma}
print -r -- "configured: $PWD"
"#
        ),
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let root = workbays_root(directory.path());
    let moved = root.join("alpha");
    assert!(
        reported.contains("restored status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("moved: {}", moved.display())),
        "the shell did not move into the restored bay: {reported}"
    );
    assert!(
        reported.contains(&format!("stayed: {}", moved.display())),
        "a restore that declined the move moved the shell anyway: {reported}"
    );
    assert!(
        reported.contains(&format!("configured: {}", root.join("gamma").display())),
        "the configured move did not happen: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a restore that moved the shell warned anyway"
    );
}

#[test]
fn the_wrapper_takes_the_shell_out_of_a_closed_bay() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    // The bay an interactive shell is inside is renamed away by the close, so
    // the wrapper's change of directory is the only thing keeping the shell
    // somewhere that exists.
    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
cd "$HOME/workbays/alpha"
bay close --bay alpha
print -r -- "closed status: $?"
print -r -- "moved: $PWD"
"#,
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(
        reported.contains("closed status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("moved: {}", directory.path().display())),
        "the shell stayed in the archived bay: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a close that moved the shell warned anyway"
    );
}

#[test]
fn the_wrapper_follows_a_restored_bay_out_of_the_archive() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let name = archived_bay(directory.path(), "alpha");

    // Nothing in the configuration asks for the move. The shell is standing in
    // the archive entry the restore renames, so following the bay is what keeps
    // it somewhere that exists.
    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
cd "$HOME/workbays/.archive/{name}"
bay restore {name}
print -r -- "restored status: $?"
print -r -- "moved: $PWD"
"#
        ),
    );

    assert!(
        output.status.success(),
        "the shell script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(
        reported.contains("restored status: 0"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!(
            "moved: {}",
            workbays_root(directory.path()).join("alpha").display()
        )),
        "the shell stayed in the archive entry: {reported}"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a restore that moved the shell warned anyway"
    );
}

#[test]
fn turning_completion_off_runs_a_normal_command() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    let target = directory.path().join("target");
    fs::create_dir_all(&target).expect("creates a directory");
    let (stub, recorded) = directive_stub(directory.path(), &target, 3);

    // `COMPLETE=0` turns completion off for the binary, so the wrapper has to
    // treat it as an ordinary run: a directive file is made, and the shell moves.
    let output = run_in_zsh(
        directory.path(),
        &format!(
            r#"
eval "$(bay shell init zsh)"
path=('{}' $path)
COMPLETE=0 bay
print -r -- "status: $?"
print -r -- "directory: $PWD"
"#,
            stub.display()
        ),
    );

    let reported = success(&output);
    assert!(
        reported.contains("status: 3"),
        "the command's status was not kept: {reported}"
    );
    assert!(
        reported.contains(&format!("directory: {}", target.display())),
        "a completion request was not treated as an ordinary run: {reported}"
    );
    assert!(
        !fs::read_to_string(&recorded)
            .expect("reads the record")
            .is_empty(),
        "the wrapper exported no directive path"
    );
}

#[test]
fn the_wrapper_leaves_the_shell_where_it_was_without_a_directive() {
    if !have_zsh() {
        return;
    }

    let directory = TempDir::new().expect("creates a temporary directory");
    create_bay(directory.path(), "alpha");

    let output = run_in_zsh(
        directory.path(),
        r#"
eval "$(bay shell init zsh)"
bay status --bay alpha >/dev/null
print -r -- "directory: $PWD"
"#,
    );

    let reported = success(&output);
    let expected = directory.path().canonicalize().expect("resolves the path");
    assert!(
        reported.contains(&format!("directory: {}", expected.display())),
        "the shell moved without a directive: {reported}"
    );
}
