//! Projects added to a bay: where they are cloned from and where they land.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde::Serialize;

use crate::bay::abbreviate_home;
use crate::error::Error;

/// A repository to clone into a bay.
///
/// The name is the last segment of the URL with a trailing `.git` removed, so
/// `https://github.com/owner/repo.git` becomes `repo`. That name is also the
/// directory the project occupies in the bay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Repo {
    url: String,
    name: String,
}

impl Repo {
    /// Validates a repository URL and derives the project's directory name.
    ///
    /// Only `https://` and `ssh://` URLs and the scp-like `[user@]host:path`
    /// form are accepted. Git's other transports are rejected: `ext::` runs a
    /// command, and a local path would clone whatever the caller can reach
    /// rather than a remote.
    pub fn parse(value: &str) -> Result<Self, Error> {
        if value.is_empty()
            || value.starts_with('-')
            || has_transport_prefix(value)
            || value
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(Error::InvalidRepoUrl {
                url: value.to_owned(),
            });
        }

        let path = if let Some(rest) = value
            .strip_prefix("https://")
            .or_else(|| value.strip_prefix("ssh://"))
        {
            // The host must be there and the path must follow a slash.
            rest.split_once('/')
                .filter(|(host, _)| !host.is_empty())
                .map(|(_, path)| path)
        } else if is_scp_like(value) {
            value.split_once(':').map(|(_, path)| path)
        } else {
            None
        };

        let last = path
            .and_then(last_segment)
            .ok_or_else(|| Error::InvalidRepoUrl {
                url: value.to_owned(),
            })?;
        let name = last.strip_suffix(".git").unwrap_or(last);

        if !is_usable_directory_name(name) {
            return Err(Error::UnsupportedRepoName {
                url: value.to_owned(),
                name: last.to_owned(),
            });
        }

        Ok(Self {
            url: value.to_owned(),
            name: name.to_owned(),
        })
    }
}

/// A project that was cloned into a bay.
#[derive(Debug)]
pub struct Added {
    /// The project's directory inside the bay.
    pub path: PathBuf,
    /// The repository's name, which is the name of its directory.
    pub name: String,
    /// The URL the project was cloned from.
    pub url: String,
}

impl Added {
    /// Renders the added project for a person, abbreviating a path below
    /// `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        format!(
            "✓ Added project {} to {}",
            self.name,
            abbreviate_home(&self.path, home)
        )
    }

    /// Renders the added project as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            path: String,
            name: &'a str,
            url: &'a str,
        }

        let view = View {
            path: self.path.to_string_lossy().into_owned(),
            name: &self.name,
            url: &self.url,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }
}

/// Clones a repository into a bay, at the directory its name gives.
///
/// The directory is created exclusively before git runs, so an existing
/// project, file, or anything else at that path is a collision rather than
/// something a clone writes into. If the clone fails, the directory this
/// attempt created is removed so a retry is not blocked by a partial clone.
pub fn add(bay: &Path, repo: &Repo) -> Result<Added, Error> {
    let path = bay.join(&repo.name);

    fs::create_dir(&path).map_err(|source| match source.kind() {
        io::ErrorKind::AlreadyExists => Error::ProjectExists { path: path.clone() },
        _ => Error::CreateProjectDirectory {
            path: path.clone(),
            source,
        },
    })?;

    if let Err(reason) = clone(bay, &repo.url, &path) {
        // The directory was created empty for this clone, so everything in it
        // came from the failed attempt. Leaving it would block a retry.
        if let Err(source) = fs::remove_dir_all(&path) {
            return Err(Error::CleanFailedClone {
                path,
                reason,
                source,
            });
        }
        return Err(Error::CloneProject {
            url: repo.url.clone(),
            path,
            reason: format!("{reason}; the directory was removed"),
        });
    }

    Ok(Added {
        path,
        name: repo.name.clone(),
        url: repo.url.clone(),
    })
}

/// Runs `git clone`, returning git's explanation when it fails.
fn clone(bay: &Path, url: &str, path: &Path) -> Result<(), String> {
    let output = Command::new("git")
        .current_dir(bay)
        .args(["clone", "--"])
        .arg(url)
        .arg(path)
        .output()
        .map_err(|source| format!("running git: {source}"))?;

    if output.status.success() {
        return Ok(());
    }

    Err(failure_reason(&output))
}

/// Git's explanation of a failed clone, without its progress output.
///
/// Git writes progress to stderr before a failure and does not always label
/// the cause with `fatal:` or `error:`. For example, ssh puts `Permission
/// denied (publickey)` on its own line. Known progress lines are dropped and
/// everything else is kept, so the cause survives.
fn failure_reason(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    let lines: Vec<&str> = stderr
        .split(['\n', '\r'])
        .chain(stdout.split(['\n', '\r']))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_progress_line(line))
        .collect();

    if lines.is_empty() {
        format!("git clone exited with {}", output.status)
    } else {
        lines.join("; ")
    }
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

/// Whether a value begins with a transport helper prefix, as `ext::` does.
///
/// Git reads `<transport>::<address>` as a remote helper, and a helper runs a
/// command. The prefix is a single token: a slash means the `::` is inside a
/// URL path, and a colon means it is inside an scp-like path, so neither is a
/// transport helper. That leaves an IPv6 literal such as
/// `ssh://[::1]/owner/repo.git` alone.
fn has_transport_prefix(value: &str) -> bool {
    match value.split_once("::") {
        Some((prefix, _)) => !prefix.contains('/') && !prefix.contains(':'),
        None => false,
    }
}

/// Whether a value is the scp-like `[user@]host:path` form.
fn is_scp_like(value: &str) -> bool {
    if value.contains("://") {
        return false;
    }

    match value.split_once(':') {
        Some((host, _)) => !host.is_empty() && !host.contains('/'),
        None => false,
    }
}

/// The last non-empty segment of a URL's path.
fn last_segment(path: &str) -> Option<&str> {
    let path = path.trim_end_matches('/');

    path.rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
}

/// Whether a repository name can be a single directory name in a bay.
fn is_usable_directory_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|character| matches!(character, '/' | '\\'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn name(value: &str) -> String {
        Repo::parse(value).expect("a valid repository URL").name
    }

    #[test]
    fn derives_the_name_from_https_urls() {
        for value in [
            "https://github.com/owner/repo.git",
            "https://github.com/owner/repo",
            "https://github.com/owner/repo/",
        ] {
            assert_eq!(name(value), "repo", "{value}");
        }
    }

    #[test]
    fn derives_the_name_from_ssh_urls() {
        for value in [
            "ssh://git@github.com/owner/repo.git",
            "ssh://git@github.com:2222/owner/repo.git",
            "ssh://git@github.com/group/subgroup/repo.git",
            "ssh://[::1]/owner/repo.git",
        ] {
            assert_eq!(name(value), "repo", "{value}");
        }
    }

    #[test]
    fn derives_the_name_from_scp_like_urls() {
        for value in [
            "git@github.com:owner/repo.git",
            "git@github.com:owner/repo",
            "github.com:owner/repo.git",
            "git@github.com:repo.git",
        ] {
            assert_eq!(name(value), "repo", "{value}");
        }
    }

    #[test]
    fn keeps_a_double_colon_that_is_part_of_the_path() {
        assert_eq!(name("git@github.com:owner/a::b.git"), "a::b");
        assert_eq!(name("ssh://[::1]/owner/a::b.git"), "a::b");
    }

    #[test]
    fn keeps_dots_that_are_not_the_git_suffix() {
        assert_eq!(name("https://github.com/owner/my.repo.git"), "my.repo");
    }

    #[test]
    fn rejects_values_that_are_not_remote_urls() {
        for value in [
            "",
            "repo",
            "owner/repo",
            "/tmp/repo",
            "./repo",
            "../repo",
            "~/repo",
            "file:///tmp/repo",
            "http://github.com/owner/repo.git",
            "git://github.com/owner/repo.git",
            "ftp://github.com/owner/repo.git",
            "ext::sh",
            "foo::bar",
            "-https://github.com/owner/repo.git",
            "https://github.com/owner/repo with space.git",
            "https://github.com",
            "https://",
            "https:///owner/repo.git",
            "https://github.com/",
            "ssh://git@github.com",
            "ssh://",
            "ssh:///owner/repo.git",
            "git@github.com:",
        ] {
            assert!(
                matches!(Repo::parse(value), Err(Error::InvalidRepoUrl { url }) if url == value),
                "accepted {value:?}"
            );
        }
    }

    #[test]
    fn rejects_repository_names_that_cannot_be_directories() {
        for value in [
            "https://github.com/owner/.git",
            "https://github.com/owner/.hidden",
            "https://github.com/owner/..",
        ] {
            let expected = value.rsplit('/').next().expect("a segment");
            assert!(
                matches!(
                    Repo::parse(value),
                    Err(Error::UnsupportedRepoName { url, name })
                        if url == value && name == expected
                ),
                "accepted {value:?}"
            );
        }
    }

    #[test]
    fn describe_abbreviates_a_path_below_home() {
        let added = Added {
            path: PathBuf::from("/home/woba/workbays/fix-retry/repo"),
            name: "repo".to_owned(),
            url: "https://github.com/owner/repo.git".to_owned(),
        };

        assert_eq!(
            added.describe(Some(OsString::from("/home/woba"))),
            "✓ Added project repo to ~/workbays/fix-retry/repo"
        );
    }

    #[test]
    fn json_names_the_project_its_directory_and_its_url() {
        let directory = TempDir::new().expect("temp dir");
        let added = Added {
            path: directory.path().join("repo"),
            name: "repo".to_owned(),
            url: "https://github.com/owner/repo.git".to_owned(),
        };

        let value: serde_json::Value =
            serde_json::from_str(&added.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "path": added.path,
                "name": "repo",
                "url": "https://github.com/owner/repo.git",
            })
        );
    }

    #[cfg(unix)]
    /// A failed `git clone` output built from lines real git writes.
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
            failure_reason(&output).starts_with("git clone exited with "),
            "unexpected reason: {}",
            failure_reason(&output)
        );
    }
}
