//! Tests for `scripts/check-stub-revisions.sh`, which refuses a bundled skill
//! stub whose text changed without its revision rising, and for the tag check in
//! `.githooks/pre-push`.
//!
//! Every test builds a real repository in a temporary directory and runs the
//! script, or the hook, in it with `sh`, so both are exercised against the git
//! behavior they have to read rather than against a description of it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

/// The script under test.
fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check-stub-revisions.sh")
}

/// The pre-push hook under test.
fn hook() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(".githooks/pre-push")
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

/// The text of a stub whose `metadata.version` holds `value` exactly as written,
/// so a test can quote it or leave it bare, differing from another stub with
/// `marker`.
fn stub_written_as(value: &str, marker: &str) -> String {
    format!(
        "---\nname: \"demo\"\ndescription: \"A skill for the test to install\"\nmetadata:\n  version: {value}\n---\n\nRun `bay skills get demo` and follow the guide it prints.{marker}\n"
    )
}

/// The text of a stub recording `revision`, quoted the way the bundled stubs
/// write it and differing from another stub with `marker`.
fn stub(revision: &str, marker: &str) -> String {
    stub_written_as(&format!("\"{revision}\""), marker)
}

/// The text of a stub with no `metadata.version` field.
fn stub_without_revision(marker: &str) -> String {
    format!(
        "---\nname: \"demo\"\ndescription: \"A skill for the test to install\"\n---\n\nRun `bay skills get demo` and follow the guide it prints.{marker}\n"
    )
}

/// The text of a stub with CRLF line endings.
fn stub_with_crlf(revision: &str, marker: &str) -> String {
    stub(revision, marker).replace('\n', "\r\n")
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

/// The commit a revision names.
fn rev_parse(repository: &Path, revision: &str) -> String {
    let output = git_command(repository)
        .args(["rev-parse", revision])
        .output()
        .expect("failed to run git");

    assert!(
        output.status.success(),
        "git rev-parse {revision} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout)
        .expect("the commit id is not UTF-8")
        .trim()
        .to_string()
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

/// Asserts the script refused a revision it could not read, naming `file` and
/// the value it found rather than treating it as revision 0.
fn assert_refuses_revision(output: &Output, file: &str, value: &str) {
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
        stderr.contains(value),
        "the failure does not name the value it found: {stderr}"
    );
    assert!(
        !stderr.contains("at least revision"),
        "the failure was reported as a bump shortfall: {stderr}"
    );
    assert!(
        !stderr.contains("revision 0"),
        "the failure reported a revision of 0: {stderr}"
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

    assert_passes(&check(path, &["--since", "HEAD~1"]));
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
    assert_passes(&check(path, &["--since", "HEAD~1"]));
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

    assert_passes(&check(path, &["--since", "HEAD~1"]));
    assert_passes(&check(path, &["--since", "main"]));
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

    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 1, 2);
}

#[test]
fn a_changed_stub_with_a_lower_revision_fails() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub("3", ""));
    commit(path, "add the stub");
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "rewrite the stub and lower its revision");

    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 2, 4);
}

#[test]
fn a_base_ref_whose_revision_matches_head_fails() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub("2", ""));
    commit(path, "add the stub");
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "edit the stub and reuse its revision");

    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 2, 3);
}

#[test]
fn a_base_ref_ahead_of_head_fails() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("5", ""));
    commit(path, "add the stub");
    let file = write_stub(path, &stub("4", " Now with more words."));
    commit(path, "edit the stub below what main records");

    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 4, 6);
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
    assert_refuses(
        &check(path, &["--since", "HEAD~1"]),
        "skills/demo/SKILL.md",
        1,
        2,
    );
}

#[test]
fn a_non_integer_revision_at_the_commit_is_refused() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub("2026.12.15", ""));
    commit(path, "add a stub with a date in its revision");

    assert_refuses_revision(&check(path, &[]), &file, "2026.12.15");
}

#[test]
fn a_missing_revision_at_the_commit_is_refused() {
    let directory = repository();
    let path = directory.path();
    let file = write_stub(path, &stub_without_revision(""));
    commit(path, "add a stub with no revision");

    assert_refuses_revision(&check(path, &[]), &file, "missing");
}

#[test]
fn a_version_outside_metadata_is_not_a_revision() {
    let directory = repository();
    let path = directory.path();
    let text = "---\nname: \"demo\"\ndescription: \"A skill for the test to install\"\nversion: \"1\"\nother:\n  version: \"1\"\nmetadata:\n  note: \"not a revision\"\n---\n\nRun `bay skills get demo` and follow the guide it prints.\n";
    let file = write_stub(path, text);
    commit(path, "add a stub with versions outside metadata");

    assert_refuses_revision(&check(path, &[]), &file, "missing");
}

#[test]
fn a_crlf_stub_records_its_revision() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub_with_crlf("1", ""));
    commit(path, "add a CRLF stub");
    write_stub(path, &stub_with_crlf("1", " Now with more words."));
    commit(path, "edit the CRLF stub without bumping it");

    assert_refuses(
        &check(path, &["--since", "HEAD~1"]),
        "skills/demo/SKILL.md",
        1,
        2,
    );
}

#[test]
fn every_unreadable_revision_is_reported() {
    let directory = repository();
    let path = directory.path();
    let first = write_stub(path, &stub("2026.12.15", ""));
    fs::create_dir_all(path.join("skills").join("other")).expect("creates the skill directory");
    fs::write(path.join("skills/other/SKILL.md"), stub("nope", "")).expect("writes the stub");
    commit(path, "add two stubs with unreadable revisions");

    let output = check(path, &[]);
    assert!(!output.status.success(), "the check unexpectedly passed");
    assert!(output.stdout.is_empty(), "unexpected stdout");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains(&format!("{first}: ")), "{stderr}");
    assert!(stderr.contains("skills/other/SKILL.md: "), "{stderr}");
    assert!(stderr.contains("2026.12.15"), "{stderr}");
    assert!(stderr.contains("nope"), "{stderr}");
}

#[test]
fn a_non_integer_revision_at_a_ref_is_refused() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("2026.12.15", ""));
    commit(path, "add the stub the way the first release did");
    let file = write_stub(path, &stub("1", ""));
    commit(path, "move the stub onto integer revisions");

    let output = check(path, &["--since", "HEAD~1"]);
    assert_refuses_revision(&output, &file, "2026.12.15");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(
        stderr.contains("HEAD~1"),
        "the failure does not name the ref: {stderr}"
    );
}

#[test]
fn a_missing_revision_at_a_ref_is_refused() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub_without_revision(""));
    commit(path, "add a stub with no revision");
    let file = write_stub(path, &stub("1", ""));
    commit(path, "add an integer revision to the stub");

    let output = check(path, &["--since", "HEAD~1"]);
    assert_refuses_revision(&output, &file, "no metadata.version");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(
        stderr.contains("HEAD~1"),
        "the failure does not name the ref: {stderr}"
    );
}

#[test]
fn a_branch_based_before_integer_revisions_says_to_rebase() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("2026.12.15", ""));
    commit(path, "add the stub the way the first release did");
    git_in(path, &["tag", "v0.1.0"]);
    fs::write(path.join("README.md"), "readme\n").expect("writes a file");
    commit(path, "change something else on the old branch");

    let output = check(path, &[]);
    assert_refuses_revision(&output, "skills/demo/SKILL.md", "2026.12.15");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(
        stderr.contains("v0.1.0"),
        "the failure does not name the nearest release: {stderr}"
    );
    assert!(
        stderr.contains("Rebase onto main"),
        "the failure does not say to rebase: {stderr}"
    );
}

#[test]
fn a_changed_stub_compared_against_v0_1_0_says_to_rebase() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("2026.12.15", ""));
    commit(path, "add the stub the way the first release did");
    git_in(path, &["tag", "v0.1.0"]);
    let file = write_stub(path, &stub("1", " Now with more words."));
    commit(path, "move the stub onto integer revisions");

    let output = check(path, &[]);
    assert_refuses_revision(&output, &file, "2026.12.15");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(
        stderr.contains("v0.1.0"),
        "the failure does not name the ref: {stderr}"
    );
    assert!(
        stderr.contains("Rebase onto main"),
        "the failure does not say to rebase: {stderr}"
    );
}

#[test]
fn a_later_release_does_not_say_to_rebase() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("2026.12.15", ""));
    commit(path, "add a dated stub");
    git_in(path, &["tag", "v0.2.0"]);
    let file = write_stub(path, &stub("1", " Now with more words."));
    commit(path, "move the stub onto integer revisions");

    let output = check(path, &[]);
    assert_refuses_revision(&output, &file, "2026.12.15");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains("v0.2.0"), "{stderr}");
    assert!(
        !stderr.contains("Rebase onto main"),
        "a later release should not suggest rebasing: {stderr}"
    );
}

#[test]
fn the_base_ref_is_ignored_when_no_since_is_given() {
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
    assert_refuses(
        &check(path, &["--since", "HEAD~1"]),
        "skills/demo/SKILL.md",
        4,
        5,
    );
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
    assert_passes(&check(path, &["--since", "HEAD~1"]));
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

    assert_passes(&check(path, &["--since", "HEAD~1"]));
    assert_passes(&check(path, &[]));
}

#[test]
fn a_base_ref_that_does_not_exist_is_reported() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");

    let output = check(path, &["--since", "origin/main"]);

    assert!(!output.status.success(), "the check accepted a missing ref");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains("origin/main"), "{stderr}");
}

#[test]
fn the_commit_under_check_is_the_one_it_is_given() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("1", " Now with more words."));
    commit(path, "edit the stub without bumping it");
    let unbumped = rev_parse(path, "HEAD");
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "bump the stub");

    // The checkout's HEAD carries the bump, so a check that read HEAD would
    // pass for a branch whose pushed commit is the unbumped one.
    assert_passes(&check(path, &["--commit", "HEAD"]));
    assert_refuses(
        &check(path, &["--commit", &unbumped]),
        "skills/demo/SKILL.md",
        1,
        2,
    );
}

#[test]
fn a_bare_revision_at_head_counts_as_a_bump() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    // Bay reads a bare value, so a correct bump written without quotes is one.
    write_stub(path, &stub_written_as("2", " Now with more words."));
    commit(path, "bump the stub without quoting it");

    assert_passes(&check(path, &["--since", "HEAD~1"]));
}

#[test]
fn a_bare_revision_at_head_is_read_when_it_is_short() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    let file = write_stub(path, &stub_written_as("1", " Now with more words."));
    commit(path, "edit the stub without bumping it");

    // Read as 0, the bare revision would still be refused, but for the wrong
    // reason and at the wrong revision.
    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 1, 2);
}

#[test]
fn a_bare_revision_at_the_ref_is_read() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub_written_as("3", ""));
    commit(path, "add the stub");
    let file = write_stub(path, &stub("3", " Now with more words."));
    commit(path, "edit the stub without bumping it");

    // Read as 0, the base ref would require nothing and this would pass.
    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 3, 4);
}

#[test]
fn a_revision_with_leading_zeros_is_reported_as_a_decimal() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub_written_as("008", ""));
    commit(path, "add the stub");
    let file = write_stub(path, &stub_written_as("008", " Now with more words."));
    commit(path, "edit the stub without bumping it");

    // Read as octal, 008 is not a number at all, and the target revision would
    // be computed from it rather than from 8.
    assert_refuses(&check(path, &["--since", "HEAD~1"]), &file, 8, 9);
}

#[test]
fn the_tag_sets_the_requirement_when_the_base_ref_is_lower() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("4", ""));
    commit(path, "add the stub");
    git_in(path, &["tag", "v0.1.0"]);
    write_stub(path, &stub("1", " A"));
    commit(path, "lower the stub on main");
    write_stub(path, &stub("3", " B"));
    commit(path, "raise the stub on a branch");

    let output = check(path, &["--since", "HEAD~1"]);

    // The lower of the two requirements is the base ref, so a check that took
    // it would accept revision 3.
    assert_refuses(&output, "skills/demo/SKILL.md", 3, 5);
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(
        stderr.contains("because v0.1.0 records revision 4"),
        "the failure does not name the ref that set the requirement: {stderr}"
    );
}

#[test]
fn every_stub_that_needs_a_bump_is_reported() {
    let directory = repository();
    let path = directory.path();
    let first = write_stub(path, &stub("1", ""));
    fs::create_dir_all(path.join("skills").join("other")).expect("creates the skill directory");
    fs::write(path.join("skills/other/SKILL.md"), stub("1", "")).expect("writes the stub");
    commit(path, "add two stubs");
    fs::write(path.join(&first), stub("1", " Now with more words.")).expect("edits the stub");
    fs::write(
        path.join("skills/other/SKILL.md"),
        stub("1", " More words."),
    )
    .expect("edits the stub");
    commit(path, "edit both stubs without bumping them");

    let output = check(path, &["--since", "HEAD~1"]);

    assert!(!output.status.success(), "the check unexpectedly passed");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains("skills/demo/SKILL.md: "), "{stderr}");
    assert!(stderr.contains("skills/other/SKILL.md: "), "{stderr}");
    assert_eq!(
        stderr.matches("See AGENTS.md").count(),
        1,
        "the rule should be stated once: {stderr}"
    );
}

#[test]
fn a_stub_the_change_removes_is_not_checked() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    git_in(path, &["rm", "--quiet", "skills/demo/SKILL.md"]);
    commit(path, "remove the stub");

    // Nothing is left to carry a revision, and a removal is not an edit that
    // needs one.
    assert_passes(&check(path, &["--since", "HEAD~1"]));
    assert_passes(&check(path, &[]));
}

#[test]
fn an_unexpected_argument_is_refused() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");

    let output = check(path, &["--nope"]);

    assert_eq!(
        output.status.code(),
        Some(2),
        "a malformed command should exit 2: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "unexpected stdout");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains("--nope"), "{stderr}");
    assert!(
        stderr.contains("usage: scripts/check-stub-revisions.sh"),
        "{stderr}"
    );
}

#[test]
fn an_option_without_a_value_is_refused() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");

    for option in ["--since", "--commit"] {
        let output = check(path, &[option]);

        assert_eq!(
            output.status.code(),
            Some(2),
            "{option} without a value should exit 2: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "unexpected stdout");
        let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
        assert!(stderr.contains(option), "{stderr}");
        assert!(stderr.contains("needs a value"), "{stderr}");
    }
}

#[test]
fn a_commit_that_does_not_exist_is_reported() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");

    let output = check(path, &["--commit", "not-a-commit"]);

    assert_eq!(
        output.status.code(),
        Some(1),
        "a missing commit should exit 1: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "unexpected stdout");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr is not UTF-8");
    assert!(stderr.contains("not-a-commit"), "{stderr}");
}

#[test]
fn a_since_and_a_commit_are_both_used() {
    let directory = repository();
    let path = directory.path();
    write_stub(path, &stub("1", ""));
    commit(path, "add the stub");
    write_stub(path, &stub("1", " Now with more words."));
    commit(path, "edit the stub without bumping it");
    write_stub(path, &stub("2", " Now with more words."));
    commit(path, "bump the stub");
    let base = rev_parse(path, "HEAD~2");
    let unbumped = rev_parse(path, "HEAD~1");

    assert_refuses(
        &check(
            path,
            &["--since", base.as_str(), "--commit", unbumped.as_str()],
        ),
        "skills/demo/SKILL.md",
        1,
        2,
    );
    assert_passes(&check(
        path,
        &["--since", base.as_str(), "--commit", "HEAD"],
    ));
}

/// Runs `.githooks/pre-push` in `repository` with `refs` on its standard input,
/// in the form git hands a push to the hook.
fn pre_push(repository: &Path, refs: &str) -> Output {
    let mut child = Command::new("sh")
        .arg(hook())
        .current_dir(repository)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run the pre-push hook");

    child
        .stdin
        .take()
        .expect("the hook has a standard input")
        .write_all(refs.as_bytes())
        .expect("writes the pushed refs");

    child
        .wait_with_output()
        .expect("failed to read the hook's output")
}

#[test]
fn a_tag_named_only_on_the_remote_side_is_read_from_the_object_being_pushed() {
    let directory = repository();
    let path = directory.path();
    fs::write(
        path.join("CHANGELOG.md"),
        "# Changelog\n\n## [9.9.8] - 2026-12-01\n",
    )
    .expect("writes the changelog");
    commit(path, "a changelog without the tag's section");
    let without_section = rev_parse(path, "HEAD");
    fs::write(
        path.join("CHANGELOG.md"),
        "# Changelog\n\n## [9.9.9b] - 2026-12-02\n",
    )
    .expect("writes the changelog");
    commit(path, "a changelog with the tag's section");
    let with_section = rev_parse(path, "HEAD");

    // `git push origin HEAD:refs/tags/v9.9.9b` names the tag only on the remote
    // side, so there is no local `refs/tags/v9.9.9b` to read a changelog from.
    let deleted = "0000000000000000000000000000000000000000";
    let accepted = pre_push(
        path,
        &format!("HEAD {with_section} refs/tags/v9.9.9b {deleted}\n"),
    );
    assert_passes(&accepted);

    let refused = pre_push(
        path,
        &format!("HEAD {without_section} refs/tags/v9.9.9b {deleted}\n"),
    );
    assert!(!refused.status.success(), "the hook accepted the tag");
    assert!(refused.stdout.is_empty(), "unexpected stdout");
    let stderr = String::from_utf8(refused.stderr.clone()).expect("stderr is not UTF-8");
    assert!(
        stderr.starts_with(
            "refusing to push refs/tags/v9.9.9b: CHANGELOG.md has no \"## [9.9.9b] - YYYY-MM-DD\" section\n"
        ),
        "the refusal does not name the tag being created: {stderr}"
    );
}
