use std::fs;

use tempfile::TempDir;

use crate::support::*;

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
