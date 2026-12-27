use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::bay::abbreviate_home;
use crate::config;
use crate::error::Error;

use super::{
    DEFAULT_SKILLS_DIRECTORY, Frontmatter, Inspection, Installed, Removed, SKILL_FILE_NAME,
    SKILL_TEMP_FILE_NAME, SKILLS_DIRECTORY, Skill, State, Updated, parse_revision,
};

/// Resolves the root of the skill store, defaulting to `~/.agents`.
pub fn skill_root(directory: Option<PathBuf>, home: Option<OsString>) -> Result<PathBuf, Error> {
    let setting = if directory.is_some() {
        "--dir"
    } else {
        "the skill store"
    };
    let directory = directory.unwrap_or_else(|| PathBuf::from(DEFAULT_SKILLS_DIRECTORY));
    let path = config::setting_path(directory, setting, home)?;

    if path.is_absolute() {
        Ok(path)
    } else {
        Err(Error::NoHomeForSetting { setting })
    }
}

/// Reports each bundled stub's state under `root`.
pub fn status(root: &Path) -> Vec<Inspection> {
    Skill::stubbed()
        .map(|skill| Inspection {
            skill,
            state: inspect(skill, root),
        })
        .collect()
}

/// Reports the state of one bundled stub under `root`.
///
/// A file bay cannot read is a state rather than an error, so that `status` can
/// report it and `install --force` can replace it.
fn inspect(skill: &Skill, root: &Path) -> State {
    let path = skill_path(root, skill);
    match fs::read_to_string(&path) {
        Ok(content) => state_of(skill, &content, path),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            // A link whose target is gone occupies the path without holding a
            // skill, and only `remove` can take the link away.
            if is_dangling_link(&path) {
                State::Unexpected {
                    path,
                    revision: None,
                    reason: "the file is a symbolic link whose target is missing".to_owned(),
                }
            } else if path.parent().is_some_and(is_dangling_link) {
                State::Unexpected {
                    path,
                    revision: None,
                    reason: "the skill directory is a symbolic link whose target is missing"
                        .to_owned(),
                }
            } else {
                State::Missing { path }
            }
        }
        Err(source) => State::Unexpected {
            path,
            revision: None,
            reason: format!("the file could not be read: {source}"),
        },
    }
}

/// Whether `path` is a symbolic link whose target is missing.
fn is_dangling_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
        && fs::metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// Classifies the file installed at a bundled skill's path.
fn state_of(skill: &Skill, content: &str, path: PathBuf) -> State {
    let bundled = skill.revision();
    let Some(frontmatter) = Frontmatter::parse(content) else {
        return State::Unexpected {
            path,
            revision: None,
            reason: "the file has no readable frontmatter".to_owned(),
        };
    };

    let revision = frontmatter.version.as_deref().and_then(parse_revision);

    if frontmatter.name.as_ref() != skill.name {
        return State::Unexpected {
            path,
            revision,
            reason: format!(
                "the file names the skill \"{}\", not \"{}\"",
                frontmatter.name, skill.name
            ),
        };
    }

    let Some(installed) = revision else {
        let reason = match frontmatter.version.as_deref() {
            Some(value) => {
                format!("the file records revision \"{value}\", which is not an integer")
            }
            None => "the file records no revision".to_owned(),
        };
        return State::Unexpected {
            path,
            revision: None,
            reason,
        };
    };

    if content == skill.stub() {
        State::Current {
            revision: installed,
            path,
        }
    } else if installed < bundled {
        State::Older {
            revision: installed,
            path,
        }
    } else if installed > bundled {
        State::Newer {
            revision: installed,
            path,
        }
    } else {
        State::Unexpected {
            path,
            revision: Some(installed),
            reason: format!(
                "the file records revision {installed}, but differs from the stub bundled with bay {}",
                bay_version()
            ),
        }
    }
}

/// Installs every bundled stub under `root`.
pub fn install_all(root: &Path, force: bool) -> Result<Vec<Installed>, Error> {
    Skill::stubbed()
        .map(|skill| install(skill, root, force))
        .collect()
}

fn install(skill: &Skill, root: &Path, force: bool) -> Result<Installed, Error> {
    let state = inspect(skill, root);
    let path = state.path().to_path_buf();

    let changed = match &state {
        State::Current { .. } => false,
        State::Missing { .. } => {
            write_skill(&path, skill)?;
            true
        }
        _ if force => {
            write_skill(&path, skill)?;
            true
        }
        State::Older { revision, .. } => {
            return Err(Error::SkillOlder {
                path,
                directory: root.to_path_buf(),
                name: skill.name,
                installed: *revision,
                bundled: skill.revision(),
            });
        }
        State::Newer { revision, .. } => {
            return Err(Error::SkillDowngrade {
                path,
                directory: root.to_path_buf(),
                name: skill.name,
                installed: *revision,
                bundled: skill.revision(),
            });
        }
        State::Unexpected { reason, .. } => {
            return Err(Error::SkillUnexpected {
                path,
                directory: root.to_path_buf(),
                reason: reason.clone(),
            });
        }
    };

    Ok(Installed {
        name: skill.name.to_owned(),
        revision: skill.revision(),
        path,
        changed,
    })
}

/// Updates every bundled stub already installed under `root`.
pub fn update_all(root: &Path, force: bool) -> Result<Vec<Updated>, Error> {
    Skill::stubbed()
        .map(|skill| update(skill, root, force))
        .collect()
}

fn update(skill: &Skill, root: &Path, force: bool) -> Result<Updated, Error> {
    let state = inspect(skill, root);
    let path = state.path().to_path_buf();
    let installed = !matches!(state, State::Missing { .. });

    let changed = match &state {
        State::Missing { .. } | State::Current { .. } => false,
        State::Older { .. } => {
            write_skill(&path, skill)?;
            true
        }
        State::Newer { revision, .. } => {
            if !force {
                return Err(Error::SkillDowngrade {
                    path,
                    directory: root.to_path_buf(),
                    name: skill.name,
                    installed: *revision,
                    bundled: skill.revision(),
                });
            }
            write_skill(&path, skill)?;
            true
        }
        State::Unexpected { reason, .. } => {
            if !force {
                return Err(Error::SkillUnexpected {
                    path,
                    directory: root.to_path_buf(),
                    reason: reason.clone(),
                });
            }
            write_skill(&path, skill)?;
            true
        }
    };

    Ok(Updated {
        name: skill.name.to_owned(),
        revision: skill.revision(),
        path,
        installed,
        changed,
    })
}

/// Removes every bundled stub installed under `root`.
pub fn remove_all(root: &Path, force: bool) -> Result<Vec<Removed>, Error> {
    Skill::stubbed()
        .map(|skill| remove(skill, root, force))
        .collect()
}

fn remove(skill: &Skill, root: &Path, force: bool) -> Result<Removed, Error> {
    let state = inspect(skill, root);
    let installed_path = state.path().to_path_buf();

    let removed_path = match &state {
        State::Missing { .. } => None,
        State::Current { .. } | State::Older { .. } => {
            Some(remove_installed_stub(&installed_path)?)
        }
        State::Newer { revision, .. } => {
            if !force {
                return Err(Error::SkillNewerNotRemoved {
                    path: installed_path,
                    directory: root.to_path_buf(),
                    name: skill.name,
                    installed: *revision,
                    bundled: skill.revision(),
                });
            }
            Some(remove_installed_stub(&installed_path)?)
        }
        State::Unexpected { reason, .. } => {
            if !force {
                return Err(Error::SkillUnexpectedNotRemoved {
                    path: installed_path,
                    directory: root.to_path_buf(),
                    reason: reason.clone(),
                });
            }
            Some(remove_installed_stub(&installed_path)?)
        }
    };

    let removed = removed_path.is_some();
    Ok(Removed {
        name: skill.name.to_owned(),
        revision: state.revision(),
        path: removed_path.unwrap_or(installed_path),
        removed,
    })
}

/// Deletes an installed stub without deleting through the links it knows.
///
/// A store may link the whole skill directory rather than `SKILL.md`, which is
/// what a dotfile tool leaves behind; the file bay writes to then lives in the
/// tool's repository. Unlinking the directory takes the skill out of the store
/// and leaves the target alone, so there is no empty directory left to tidy. A
/// linked `SKILL.md` is unlinked the same way. A directory where the file belongs
/// is removed with `remove_dir`, which is non-recursive: a directory holding
/// anything is refused rather than emptied. Anything else occupying the skill's
/// own directory, such as a file, is removed, since no stub can be there.
///
/// Returns the path that was removed, which is the store's skill directory when
/// that is what was linked.
fn remove_installed_stub(path: &Path) -> Result<PathBuf, Error> {
    let directory = path.parent();

    if let Some(directory) = directory
        && let Ok(metadata) = fs::symlink_metadata(directory)
    {
        // An occupied skill directory is a link bay unlinks, or something that
        // is not a directory at all, which only `--force` reaches because the
        // state is unexpected.
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            fs::remove_file(directory).map_err(|source| Error::RemoveSkill {
                path: directory.to_path_buf(),
                source,
            })?;
            return Ok(directory.to_path_buf());
        }
    }

    let metadata = fs::symlink_metadata(path).map_err(|source| Error::RemoveSkill {
        path: path.to_path_buf(),
        source,
    })?;
    let remove_error = |source| Error::RemoveSkill {
        path: path.to_path_buf(),
        source,
    };

    if metadata.is_dir() {
        fs::remove_dir(path).map_err(remove_error)?;
    } else {
        fs::remove_file(path).map_err(remove_error)?;
    }

    // A directory holding anything else is not a leftover from this install, and
    // a failure to remove an empty one leaves nothing the stub still needs.
    if let Some(directory) = directory {
        let _ = fs::remove_dir(directory);
    }

    Ok(path.to_path_buf())
}

pub(super) fn write_skill(path: &Path, skill: &Skill) -> Result<(), Error> {
    let write_error = |source| Error::WriteSkill {
        path: path.to_path_buf(),
        source,
    };

    if let Some(directory) = path.parent() {
        if let Ok(metadata) = fs::symlink_metadata(directory) {
            // A link that resolves to a directory is kept, so a store managed by
            // a dotfile tool keeps its link. A link whose target is gone, a link
            // to something that is not a directory, and anything else occupying
            // the path are replaced so the stub has a directory to live in. Only
            // `install --force` reaches this, because the state is unexpected.
            let usable = if metadata.file_type().is_symlink() {
                fs::metadata(directory).is_ok_and(|target| target.is_dir())
            } else {
                metadata.is_dir()
            };
            if !usable {
                fs::remove_file(directory).map_err(write_error)?;
            }
        }
        fs::create_dir_all(directory).map_err(write_error)?;
    }

    // A link that resolves to a regular file is written through, so a store
    // managed by a dotfile tool keeps its link. A link that resolves to nothing,
    // or to something that is not a regular file, is replaced by a regular file
    // rather than being followed.
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() {
            if fs::metadata(path).is_ok_and(|target| target.is_file()) {
                return fs::write(path, skill.stub()).map_err(write_error);
            }
            fs::remove_file(path).map_err(write_error)?;
        } else if metadata.is_dir() {
            // Non-recursive, so a directory holding anything is refused rather
            // than emptied.
            fs::remove_dir(path).map_err(write_error)?;
        }
    }

    let temp = path.with_file_name(SKILL_TEMP_FILE_NAME);
    let result = write_replacing(&temp, path, skill.stub());
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Writes a skill to a temporary file and renames it into place, so an
/// interrupted write cannot leave a truncated skill behind.
fn write_replacing(temp: &Path, path: &Path, text: &str) -> Result<(), Error> {
    let write_error = |source| Error::WriteSkill {
        path: path.to_path_buf(),
        source,
    };

    let mut file = fs::File::create(temp).map_err(write_error)?;
    file.write_all(text.as_bytes()).map_err(write_error)?;
    file.sync_all().map_err(write_error)?;
    drop(file);
    fs::rename(temp, path).map_err(write_error)?;

    // A rename is only durable once the directory holding it is synced.
    if let Some(directory) = path.parent() {
        fs::File::open(directory)
            .and_then(|directory| directory.sync_all())
            .map_err(write_error)?;
    }

    Ok(())
}

pub(super) fn skill_path(root: &Path, skill: &Skill) -> PathBuf {
    root.join(SKILLS_DIRECTORY)
        .join(skill.name)
        .join(SKILL_FILE_NAME)
}

/// Describes every installed stub that is not the bundled one.
///
/// Returns nothing when no stub is installed or every installed stub is
/// current. A missing stub is not stale: a bay's instructions can still load
/// the guide with `bay skills get`.
pub fn stale_skill_warnings(home: Option<OsString>) -> Vec<String> {
    let Ok(root) = skill_root(None, home.clone()) else {
        return Vec::new();
    };

    Skill::stubbed()
        .filter_map(|skill| stale_warning(skill, &inspect(skill, &root), home.clone()))
        .collect()
}

/// Describes one installed stub that is not the bundled one.
fn stale_warning(skill: &Skill, state: &State, home: Option<OsString>) -> Option<String> {
    let bundled = skill.revision();

    match state {
        State::Missing { .. } | State::Current { .. } => None,
        State::Older { revision, .. } => Some(format!(
            "the installed {} skill is revision {revision}, older than the revision {bundled} bundled with bay {}. Run bay skills update to refresh it",
            skill.name,
            bay_version()
        )),
        State::Newer { revision, .. } => Some(format!(
            "the installed {} skill is revision {revision}, newer than the revision {bundled} bundled with bay {}. It was installed by a newer version of bay. Run bay skills update --force to downgrade it",
            skill.name,
            bay_version()
        )),
        State::Unexpected { reason, .. } => Some(format!(
            "the installed {} skill at {} is unrecognised ({reason}); run bay skills install --force to replace it, or remove the path by hand when --force cannot",
            skill.name,
            abbreviate_home(state.path(), home)
        )),
    }
}

/// The version of the running binary.
fn bay_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
