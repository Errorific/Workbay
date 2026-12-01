//! Running git and turning its output into something worth reporting.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A git command running in `directory`.
///
/// Arguments that are paths are added by the caller, so a path is never
/// converted to text. Variables that redirect git at another repository are
/// cleared, because they override the working directory: a `bay` run from a
/// hook would otherwise read and write the repository that started it. That
/// includes the variables `receive-pack` sets for the hooks it runs, and the
/// namespace, which changes which refs a command sees.
pub(crate) fn command(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(directory);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_QUARANTINE_PATH",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
    ] {
        command.env_remove(variable);
    }
    command
}

/// Runs git in `directory`, returning its output when it succeeds.
pub(crate) fn output(directory: &Path, arguments: &[&str]) -> Result<Output, String> {
    let output = command(directory)
        .args(arguments)
        .output()
        .map_err(|source| format!("running git: {source}"))?;

    if output.status.success() {
        Ok(output)
    } else {
        Err(failure_reason(&output))
    }
}

/// Runs git in `directory` and returns its standard output as one line.
///
/// Only the line endings are trimmed, because a path may legitimately end in a
/// space.
pub(crate) fn line(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    output(directory, arguments).map(|output| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\n', '\r'])
            .to_owned()
    })
}

/// Git's explanation of a failed command, without its progress output.
///
/// Git writes progress to stderr before a failure and does not always label
/// the cause with `fatal:` or `error:`. For example, ssh puts `Permission
/// denied (publickey)` on its own line. Known progress lines are dropped and
/// everything else is kept, so the cause survives.
pub(crate) fn failure_reason(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    let lines: Vec<&str> = stderr
        .split(['\n', '\r'])
        .chain(stdout.split(['\n', '\r']))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_progress_line(line))
        .collect();

    if lines.is_empty() {
        format!("git exited with {}", output.status)
    } else {
        lines.join("; ")
    }
}

/// Whether `path` is the top of its own checkout.
///
/// Git finds a repository by walking up from the working directory, so a
/// directory inside somebody else's checkout answers for that checkout, and a
/// command run in it would read and write that repository. A project has to be
/// its own: `git rev-parse --show-toplevel` has to resolve to the directory
/// itself, and `--absolute-git-dir` to a real `.git` directory inside it. That
/// excludes a linked worktree and a submodule, whose git directories belong to
/// another checkout, a bare repository, and a directory that merely sits
/// inside a checkout. Requiring `.git` to be a real directory also excludes a
/// checkout whose `.git` is a symbolic link.
pub(crate) fn is_checkout(candidate: &Path) -> bool {
    if !is_real_directory(candidate) {
        return false;
    }
    let Some(path) = canonical(candidate) else {
        return false;
    };
    let (Ok(top), Ok(git_dir)) = (
        line(&path, &["rev-parse", "--show-toplevel"]),
        line(&path, &["rev-parse", "--absolute-git-dir"]),
    ) else {
        return false;
    };

    let expected_git_dir = path.join(".git");
    canonical(Path::new(top.as_str())).as_deref() == Some(path.as_path())
        && canonical(Path::new(git_dir.as_str())).as_deref() == Some(expected_git_dir.as_path())
        && is_real_directory(&expected_git_dir)
}

/// Whether `path` is a directory itself rather than a link to one.
pub(crate) fn is_real_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// A path with its links resolved, which is how git reports the paths it
/// returns.
pub(crate) fn canonical(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// Whether a git line is progress or a status message rather than an
/// explanation of a failure.
fn is_progress_line(line: &str) -> bool {
    line.starts_with("Cloning into ")
        || line == "done."
        || line.starts_with("remote: Enumerating objects")
        || line.starts_with("remote: Counting objects")
        || line.starts_with("remote: Compressing objects")
        || line.starts_with("remote: Total ")
        || line.starts_with("Receiving objects")
        || line.starts_with("Resolving deltas")
        || line.starts_with("Updating files")
        || line.starts_with("Checking connectivity... done")
        || line.starts_with("You can inspect what was checked out")
        || line.starts_with("and retry with 'git restore")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    /// A failed command's output, built from lines real git writes.
    fn failed_output(stderr: &str, stdout: &str) -> Output {
        use std::os::unix::process::ExitStatusExt;

        Output {
            status: std::process::ExitStatus::from_raw(1 << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn failure_reason_keeps_a_cause_git_did_not_label() {
        // Copied from a real failed `git clone` over ssh.
        let output = failed_output(
            "Cloning into 'repo'...\ngit@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n",
            "",
        );

        assert_eq!(
            failure_reason(&output),
            "git@github.com: Permission denied (publickey).; fatal: Could not read from remote repository.; Please make sure you have the correct access rights; and the repository exists."
        );
    }

    #[cfg(unix)]
    #[test]
    fn failure_reason_drops_progress_and_checkout_instructions() {
        // Built from a real failed checkout, with the client progress meter
        // and a terminal `fatal:` line added for coverage.
        let output = failed_output(
            "Cloning into 'repo'...\nremote: Enumerating objects: 5, done.\nremote: Counting objects: 100% (5/5), done.\nremote: Compressing objects: 100% (3/3), done.\nremote: Total 5 (delta 0), reused 0 (delta 0), pack-reused 0\nReceiving objects: 100% (5/5), done.\nResolving deltas: 100% (1/1), done.\nUpdating files: 100% (2/2), done.\nChecking connectivity... done.\ndone.\nwarning: Clone succeeded, but checkout failed.\nYou can inspect what was checked out with 'git status'\nand retry with 'git restore --source=HEAD :/'\nfatal: something failed\n",
            "",
        );

        assert_eq!(
            failure_reason(&output),
            "warning: Clone succeeded, but checkout failed.; fatal: something failed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn failure_reason_uses_stdout_when_stderr_explains_nothing() {
        let output = failed_output("", "git said this on stdout\n");

        assert_eq!(failure_reason(&output), "git said this on stdout");
    }

    #[cfg(unix)]
    #[test]
    fn failure_reason_reports_the_status_when_git_says_nothing() {
        let output = failed_output("", "");

        assert!(
            failure_reason(&output).starts_with("git exited with "),
            "unexpected reason: {}",
            failure_reason(&output)
        );
    }
}
