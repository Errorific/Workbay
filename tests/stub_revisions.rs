//! Tests for `scripts/check-stub-revisions.sh`, which refuses a bundled skill
//! stub whose text changed without its revision rising.
//!
//! Every test builds a real repository in a temporary directory and runs the
//! script in it with `sh`, so the script is exercised against the git behavior
//! it has to read rather than against a description of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The script under test.
fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check-stub-revisions.sh")
}

/// A git command isolated from the user's configuration and identity.
fn git_command(repository: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", repository.join(".gitconfig-unused"))
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("LC_ALL", "C");
    command
}

/// Runs `git` in a temporary repository, failing the test when it fails.
fn git_in(repository: &Path, arguments: &[&str]) {
    let output = git_command(repository)
        .args(arguments)
        .output()
        .expect("failed to run git");

    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Creates an empty repository on `main`.
fn repository() -> TempDir {
    let directory = TempDir::new().expect("temp dir");
    git_in(directory.path(), &["init", "--initial-branch=main"]);

    directory
}

/// The text of a stub recording `revision`, differing from another stub with
/// `marker`, so two stubs can have the same revision and different text.
fn stub(revision: &str, marker: &str) -> String {
    format!(
        "---\nname: \"demo\"\ndescription: \"A skill for the test to install\"\nmetadata:\n  version: \"{revision}\"\n---\n\nRun `bay skills get demo` and follow the guide it prints.{marker}\n"
    )
}

/// Writes a bundled stub and returns its repository-relative path.
fn write_stub(repository: &Path, text: &str) -> String {
    let relative = "skills/demo/SKILL.md";
    let path = repository.join(relative);
    fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the skill directory");
    fs::write(&path, text).expect("writes the stub");

    relative.to_string()
}

/// Commits everything in the working tree so a later ref can name it.
fn commit(repository: &Path, message: &str) {
    git_in(repository, &["add", "--all"]);
    git_in(repository, &["commit", "--message", message]);
}

/// Runs the script in `repository` with `arguments`.
fn check(repository: &Path, arguments: &[&str]) -> Output {
    Command::new("sh")
        .arg(script())
        .args(arguments)
        .current_dir(repository)
        .output()
        .expect("failed to run the stub revision check")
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

/// Asserts the script refused, naming `file` and both revisions.
fn assert_refuses(output: &Output, file: &str, found: u64, needed: u64) {
    assert!(
        !output.status.success(),
        "the check unexpectedly passed: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty(), "unexpected stdout");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");

    assert!(
        stderr.starts_with(&format!("{file}: ")),
        "the failure does not name the file: {stderr}"
    );
    assert!(
        stderr.contains(&format!("revision {found}")),
        "the failure does not name the revision it found: {stderr}"
    );
    assert!(
        stderr.contains(&format!("at least revision {needed}")),
        "the failure does not name the revision it needs: {stderr}"
    );
    assert!(
        stderr.contains("AGENTS.md"),
        "the failure does not point at the rule: {stderr}"
    );
}

#[test]
fn a_stub_the_tag_does_not_have_passes() {
    let directory = repository();
    let path = directory.path();
    // The release predates the stub, so there is no revision to beat.
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    commit(path, "initial");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");

    assert_passes(&check(path, &["HEAD~1"]));
    assert_passes(&check(path, &[]));
}

#[test]
fn an_unchanged_stub_needs_no_bump() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    commit(path, "change something else");

    // The stub is untouched, so its revision has nothing to be greater than.
    assert_passes(&check(path, &["HEAD~1"]));
    assert_passes(&check(path, &[]));
}

#[test]
fn a_changed_stub_with_a_bump_passes() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "edit the stub and bump it");

    assert_passes(&check(path, &["HEAD~1"]));
    assert_passes(&check(path, &["main"]));
}

#[test]
fn a_changed_stub_without_a_bump_fails() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("1", " Now with more words."));
    commit(path, "edit the stub without bumping it");

    assert_refuses(&check(path, &["HEAD~1"]), &file, 1, 2);
}

#[test]
fn a_changed_stub_with_a_lower_revision_fails() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub("3", ""));
    commit(path, "add the stub");
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "rewrite the stub and lower its revision");

    assert_refuses(&check(path, &["HEAD~1"]), &file, 2, 4);
}

#[test]
fn a_base_ref_whose_revision_matches_head_fails() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub("2", ""));
    commit(path, "add the stub");
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "edit the stub and reuse its revision");

    assert_refuses(&check(path, &["HEAD~1"]), &file, 2, 3);
}

#[test]
fn a_base_ref_ahead_of_head_fails() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("5", ""));
    commit(path, "add the stub");
    let file = write_stub(path, &stub("4", " Now with more words."));
    commit(path, "edit the stub below what main records");

    assert_refuses(&check(path, &["HEAD~1"]), &file, 4, 6);
}

#[test]
fn a_released_revision_above_head_fails() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("4", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    let file = write_stub(path, &stub("3", " Now with more words."));
    commit(path, "edit the stub below the released revision");

    // Without a base ref only the tag is compared, and it is enough to refuse.
    assert_refuses(&check(path, &[]), &file, 3, 5);
}

#[test]
fn no_tags_pass() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    write_stub(path, &stub("1", " Now with more words."));
    commit(path, "edit the stub without bumping it");

    // There is nothing released to compare against, so the revision alone is
    // no reason to refuse.
    assert_passes(&check(path, &[]));
    // A base ref is still compared when one is given, and this edit did not
    // bump the revision past it.
    assert_refuses(&check(path, &["HEAD~1"]), "skills/demo/SKILL.md", 1, 2);
}

#[test]
fn a_tag_with_a_revision_that_is_not_an_integer_counts_as_zero() {
    let directory = repository();
    let path = directory.path();
    // The first release predates the stub scheme and recorded a date.
    write_stub(path, &stub("2026.12.15", ""));
    commit(path, "add the stub the way the first release did");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("1", ""));
    commit(path, "move the stub onto integer revisions");

    assert_passes(&check(path, &["HEAD~1"]));
    assert_passes(&check(path, &[]));
}

#[test]
fn the_base_ref_is_ignored_without_an_argument() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("4", " Now with more words."));
    commit(path, "rewrite the stub");
    write_stub(path, &stub("4", " Now with different words."));
    commit(path, "rewrite the stub again");

    // The base ref records revision 4, so an edit that keeps it is refused.
    assert_refuses(&check(path, &["HEAD~1"]), "skills/demo/SKILL.md", 4, 5);
    // Without an argument only the release is compared, and it records 1.
    assert_passes(&check(path, &[]));
}

#[test]
fn an_unchanged_stub_passes_without_a_base_ref_when_the_tag_records_its_revision() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("2", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    commit(path, "change something else");

    // The stub's text is the released text, so its revision is not behind.
    assert_passes(&check(path, &[]));
    assert_passes(&check(path, &["HEAD~1"]));
}

#[test]
fn a_guide_is_not_checked() {
    let directory = repository();
    let path = directory.path();
    fs::create_dir_all(path.join("assets").join("skills")).expect("creates the asset directory");
    fs::write(path.join("assets/skills/demo.md"), "The guide.\n").expect("writes the guide");
    commit(path, "add the guide");
    git_in(path, &["tag", "v0.1.0"]);
    // A guide carries no revision, so it has nothing to bump.
    fs::write(
        path.join("assets/skills/demo.md"),
        "The guide, rewritten.\n",
    )
    .expect("rewrites the guide");
    commit(path, "rewrite the guide");

    assert_passes(&check(path, &["HEAD~1"]));
    assert_passes(&check(path, &[]));
}

#[test]
fn a_base_ref_that_does_not_exist_is_reported() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");

    let output = check(path, &["origin/main"]);

    assert!(!output.status.success(), "the check accepted a missing ref");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains("origin/main"), "{stderr}");
}
