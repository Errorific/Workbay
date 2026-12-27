use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use crate::error::Error;

use super::{
    APP_DIRECTORY, ARCHIVE_RETENTION_DAYS_SETTING, CD_AFTER_CLOSE_TARGET_SETTING, Config,
    DEFAULT_ARCHIVE_RETENTION_DAYS, DEFAULT_CD_AFTER_CLOSE_TARGET,
    DEFAULT_LIBRARY_UPDATE_FAILURE_THRESHOLD, DEFAULT_LIBRARY_UPDATE_THREADS,
    DEFAULT_WORKBAYS_ROOT, FILE_NAME, FileConfig, PROJECT_LIBRARY_SETTING, Resolved, Setting,
    WORKBAYS_ROOT_SETTING, template,
};

/// Interprets an environment variable as a directory.
///
/// Empty and relative values are rejected because they would resolve against
/// the process's working directory, which for `bay` is a bay that a later
/// command may archive.
fn absolute_directory(value: Option<OsString>) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|directory| directory.is_absolute())
}

/// Applies defaults to the configuration file's contents.
///
/// This is the one place that knows which file field is which setting, so the
/// record of what the file named is built here rather than being tracked by
/// every field separately.
pub(super) fn resolve(file: FileConfig, home: Option<OsString>) -> Result<Config, Error> {
    let mut set = BTreeSet::new();

    let root = match file.workbays_root {
        Some(path) => {
            set.insert(Setting::WorkbaysRoot);
            path
        }
        None => PathBuf::from(DEFAULT_WORKBAYS_ROOT),
    };
    let workbays_root = setting_path(root, WORKBAYS_ROOT_SETTING, home.clone())?;

    let archive_retention_days = match file.archive_retention_days {
        Some(0) => {
            return Err(Error::SettingDaysNotPositive {
                setting: ARCHIVE_RETENTION_DAYS_SETTING,
            });
        }
        Some(days) => {
            set.insert(Setting::ArchiveRetentionDays);
            days
        }
        None => DEFAULT_ARCHIVE_RETENTION_DAYS,
    };

    let entries = match file.project_library {
        Some(entries) => {
            set.insert(Setting::ProjectLibrary);
            entries
        }
        None => Vec::new(),
    };
    let project_library = entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| match entry.path {
            Some(path) => setting_path(path, PROJECT_LIBRARY_SETTING, home.clone()),
            None => Err(Error::SettingPathMissing {
                setting: PROJECT_LIBRARY_SETTING,
                number: index + 1,
            }),
        })
        .collect::<Result<Vec<_>, Error>>()?;

    let target = match file.cd_after_close_target {
        Some(path) => {
            set.insert(Setting::CdAfterCloseTarget);
            path
        }
        None => PathBuf::from(DEFAULT_CD_AFTER_CLOSE_TARGET),
    };
    let cd_after_close_target = setting_path(target, CD_AFTER_CLOSE_TARGET_SETTING, home)?;

    let library_update_threads = positive(
        &mut set,
        Setting::LibraryUpdateThreads,
        file.library_update_threads,
        DEFAULT_LIBRARY_UPDATE_THREADS,
    )?;
    let library_update_failure_threshold = positive(
        &mut set,
        Setting::LibraryUpdateFailureThreshold,
        file.library_update_failure_threshold,
        DEFAULT_LIBRARY_UPDATE_FAILURE_THRESHOLD,
    )?;

    Ok(Config {
        workbays_root,
        archive_retention_days,
        project_library,
        library_update_threads,
        library_update_failure_threshold,
        cd_after_create: flag(
            &mut set,
            Setting::CdAfterCreate,
            file.cd_after_create,
            false,
        ),
        cd_after_restore: flag(
            &mut set,
            Setting::CdAfterRestore,
            file.cd_after_restore,
            false,
        ),
        cd_after_close: flag(&mut set, Setting::CdAfterClose, file.cd_after_close, true),
        cd_after_close_target,
        check_installed_skills: flag(
            &mut set,
            Setting::CheckInstalledSkills,
            file.check_installed_skills,
            true,
        ),
        set,
    })
}

/// Records a boolean setting the file named, and returns its value.
fn flag(set: &mut BTreeSet<Setting>, setting: Setting, value: Option<bool>, default: bool) -> bool {
    if value.is_some() {
        set.insert(setting);
    }

    value.unwrap_or(default)
}

/// Records a positive whole-number setting the file named, and returns its
/// value. Zero is rejected, naming the setting.
fn positive(
    set: &mut BTreeSet<Setting>,
    setting: Setting,
    value: Option<usize>,
    default: usize,
) -> Result<usize, Error> {
    match value {
        Some(0) => Err(Error::SettingNotPositive {
            setting: setting.name(),
        }),
        Some(value) => {
            set.insert(setting);
            Ok(value)
        }
        None => Ok(default),
    }
}

/// Validates a path setting, expanding a leading `~` when the home directory
/// is available.
///
/// A `~` that cannot be expanded is kept as written. Reading the configuration
/// then still succeeds, and a command that needs the path reports the
/// environment problem through [`Config::absolute_workbays_root`].
pub(crate) fn setting_path(
    value: PathBuf,
    setting: &'static str,
    home: Option<OsString>,
) -> Result<PathBuf, Error> {
    if value.as_os_str().is_empty() {
        return Err(Error::SettingPathEmpty { setting });
    }

    if value.is_absolute() {
        return Ok(value);
    }

    match value.strip_prefix("~") {
        Ok(rest) => match absolute_directory(home) {
            // A bare `~` is the home directory itself, and joining an empty
            // path onto it would carry a trailing separator into a directive
            // and into what `bay config show` prints.
            Some(home) if rest.as_os_str().is_empty() => Ok(home),
            Some(home) => Ok(home.join(rest)),
            None => Ok(value),
        },
        Err(_) => {
            let unsupported = value
                .components()
                .next()
                .and_then(|component| match component {
                    Component::Normal(name) => name.to_str(),
                    _ => None,
                })
                .is_some_and(|name| name.starts_with('~'));

            if unsupported {
                Err(Error::SettingPathUnsupportedTilde {
                    setting,
                    path: value,
                })
            } else {
                Err(Error::SettingPathNotAbsolute {
                    setting,
                    path: value,
                })
            }
        }
    }
}

pub(super) fn path_from(
    xdg_config_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, Error> {
    let base = match absolute_directory(xdg_config_home) {
        Some(directory) => directory,
        None => match absolute_directory(home) {
            Some(home) => home.join(".config"),
            None => return Err(Error::NoConfigDirectory),
        },
    };

    Ok(base.join(APP_DIRECTORY).join(FILE_NAME))
}

pub(super) fn load_from(path: PathBuf, home: Option<OsString>) -> Result<Resolved, Error> {
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(Resolved {
                config: resolve(FileConfig::default(), home)?,
                path,
                present: false,
            });
        }
        Err(source) => return Err(Error::ReadConfig { path, source }),
    };

    let file = toml::from_str(&text).map_err(|source| Error::ParseConfig {
        path: path.clone(),
        source,
    })?;
    let config = resolve(file, home)?;

    Ok(Resolved {
        config,
        path,
        present: true,
    })
}

pub(super) fn seed_at(path: &Path) -> Result<(), Error> {
    let write_error = |source| Error::WriteConfig {
        path: path.to_path_buf(),
        source,
    };

    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(write_error)?;
    }

    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => file,
        Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
            return Err(Error::ConfigExists {
                path: path.to_path_buf(),
            });
        }
        Err(source) => return Err(write_error(source)),
    };

    let template = template::render(&mut toml::Table::new())?;

    if let Err(source) = file.write_all(template.as_bytes()) {
        drop(file);
        // A partial file would make the next attempt fail as already existing.
        // A process killed mid-write still leaves one, and the template is
        // comments only, so a partial file still parses.
        let _ = fs::remove_file(path);
        return Err(write_error(source));
    }

    Ok(())
}
