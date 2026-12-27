//! Projects found in the configured project libraries.
//!
//! A project in a library is a checkout on this machine. Adding one by name
//! copies it into a bay rather than cloning it from its remote, so the copy
//! shares its file data with the original through the filesystem's
//! copy-on-write support and costs almost no disk.
mod checkout;
mod update;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::bay;
use crate::error::Error;
use crate::git;

pub use checkout::find;
pub(crate) use checkout::{check_source, copy};
pub use update::{ProjectUpdate, UpdateOptions, UpdateReport, UpdateStatus, update};

/// Markers that mean a repository is in the middle of an operation.
///
/// A copy taken while git is rewriting a repository can miss objects or read
/// refs that are about to change, so adding one refuses rather than risk it.
const BUSY_MARKERS: &[&str] = &[
    "index.lock",
    "shallow.lock",
    "gc.pid",
    "rebase-merge",
    "rebase-apply",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
];

/// The remote the copy is given, pointing at the checkout it came from.
///
/// It names another checkout on this machine rather than a server, so it is
/// left out of a project's answer when that project has a remote of its own.
pub(crate) const LOCAL_REMOTE: &str = "local";

/// Git configuration that finds no hooks, used while the copy is being made.
const HOOKS_DISABLED: &str = "core.hooksPath=/dev/null";

/// A project's name, valid as a single directory name.
///
/// A name given on the command line is a directory name in one of the
/// configured libraries, never a path or a URL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Name(String);

impl Name {
    /// Validates a name given on the command line.
    pub fn parse(value: &str) -> Result<Self, Error> {
        if is_usable_directory_name(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(Error::InvalidProjectName {
                name: value.to_owned(),
            })
        }
    }

    /// The name as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A project found in the library.
#[derive(Debug)]
pub struct Project {
    /// The checkout's path, which is the library joined with the name.
    pub path: PathBuf,
    /// The project's name, which is the directory it occupies in a bay.
    pub name: String,
}

/// What the copy has where its work can be stored.
#[derive(Debug)]
pub(crate) struct Copied {
    /// The URL the copy's `origin` remote points at, when it has one.
    pub origin: Option<String>,
    /// Whether the copy has a remote other than the `local` one.
    pub has_remote: bool,
}

/// A project found in a library by a listing.
#[derive(Debug)]
pub struct Listed {
    /// The project's name, which is the directory it occupies in a bay.
    pub name: String,
    /// The checkout's path in the library.
    pub path: PathBuf,
    /// The earlier library's checkout with the same name, when one shadows it.
    pub shadowed_by: Option<PathBuf>,
}

/// The projects found across the configured libraries.
#[derive(Debug)]
pub struct Listing {
    /// Every project found, ordered by name and then by library order.
    pub projects: Vec<Listed>,
}

impl Listing {
    /// Renders the listing for a person, abbreviating paths below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        if self.projects.is_empty() {
            return "No projects in the configured project libraries".to_owned();
        }

        let width = self
            .projects
            .iter()
            .map(|project| project.name.chars().count())
            .chain(std::iter::once("Name".len()))
            .max()
            .unwrap_or("Name".len());

        let mut out = format!("  {:<width$}  Path\n", "Name");
        for project in &self.projects {
            let path = bay::abbreviate_home(&project.path, home.clone());
            out.push_str(&format!("  {:<width$}  {path}", project.name));
            if let Some(winner) = &project.shadowed_by {
                out.push_str(&format!(
                    " (shadowed by {})",
                    bay::abbreviate_home(winner, home.clone())
                ));
            }
            out.push('\n');
        }
        out.push('\n');

        let count = self.projects.len();
        let noun = if count == 1 { "project" } else { "projects" };
        out.push_str(&format!("{count} {noun}"));
        out
    }

    /// Renders the listing as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct ProjectView {
            name: String,
            path: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            shadowed_by: Option<String>,
        }

        #[derive(Serialize)]
        struct View {
            projects: Vec<ProjectView>,
        }

        let projects = self
            .projects
            .iter()
            .map(|project| ProjectView {
                name: project.name.clone(),
                path: project.path.to_string_lossy().into_owned(),
                shadowed_by: project
                    .shadowed_by
                    .as_ref()
                    .map(|winner| winner.to_string_lossy().into_owned()),
            })
            .collect();

        Ok(serde_json::to_string_pretty(&View { projects })?)
    }
}

/// Lists the projects in the configured libraries.
///
/// Only immediate children of each library are considered, and an entry counts
/// only when it passes the same checkout check `bay add` uses. Missing
/// libraries are skipped, while a library that exists but cannot be read is an
/// error. The same physical library directory configured more than once,
/// including through a symlink alias, is read once at its first configured
/// path. Projects are ordered by name and then by the order of the libraries,
/// with a later checkout of the same name marked as shadowed by the first.
pub fn list(libraries: &[PathBuf]) -> Result<Listing, Error> {
    let mut projects = Vec::new();
    let mut seen_libraries: BTreeSet<PathBuf> = BTreeSet::new();

    for library in libraries {
        let identity = match fs::canonicalize(library) {
            Ok(path) => path,
            Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(Error::ReadProjectLibrary {
                    path: library.clone(),
                    source,
                });
            }
        };
        if !seen_libraries.insert(identity) {
            continue;
        }

        let entries = match fs::read_dir(library) {
            Ok(entries) => entries,
            Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(Error::ReadProjectLibrary {
                    path: library.clone(),
                    source,
                });
            }
        };

        for entry in entries {
            let entry = entry.map_err(|source| Error::ReadProjectLibrary {
                path: library.clone(),
                source,
            })?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_usable_directory_name(&name) {
                continue;
            }

            let path = entry.path();
            if !git::is_real_directory(&path)
                || !git::is_real_directory(&path.join(".git"))
                || !git::is_checkout(&path)
            {
                continue;
            }

            projects.push(Listed {
                name,
                path,
                shadowed_by: None,
            });
        }
    }

    projects.sort_by(|left, right| left.name.cmp(&right.name));

    let mut winners: BTreeMap<String, PathBuf> = BTreeMap::new();
    for project in &mut projects {
        if let Some(winner) = winners.get(&project.name) {
            project.shadowed_by = Some(winner.clone());
        } else {
            winners.insert(project.name.clone(), project.path.clone());
        }
    }

    Ok(Listing { projects })
}

/// The marker in a checkout's git directory that says an operation is running.
fn busy_marker(path: &Path) -> Option<&'static str> {
    let git_dir = path.join(".git");
    BUSY_MARKERS
        .iter()
        .copied()
        .find(|marker| git_dir.join(marker).exists())
}

/// Whether a value can be a project's directory name.
pub(crate) fn is_usable_directory_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|character| matches!(character, '/' | '\\'))
}

#[cfg(test)]
mod tests;
