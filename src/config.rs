//! The user configuration: where it lives, how it is loaded, and how a starter
//! file is seeded.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Error;

/// Directory below the user's configuration directory that holds `bay`'s
/// configuration.
const APP_DIRECTORY: &str = "workbay";

/// File name of the configuration within [`APP_DIRECTORY`].
const FILE_NAME: &str = "config.toml";

/// Directory below the home directory that holds bays when `workbays_root` is
/// not set, written in the syntax a path setting accepts.
const DEFAULT_WORKBAYS_ROOT: &str = "~/workbays";

/// Name of the setting that holds the workbays root, as written in errors.
const WORKBAYS_ROOT_SETTING: &str = "workbays_root";

/// Name of the setting that holds how many days archived bays are kept.
const ARCHIVE_RETENTION_DAYS_SETTING: &str = "archive_retention_days";

/// How many days archived bays are kept when `archive_retention_days` is not
/// set.
const DEFAULT_ARCHIVE_RETENTION_DAYS: u64 = 30;

/// Name of the setting that holds the libraries projects are looked up in, as
/// written in errors.
const PROJECT_LIBRARY_SETTING: &str = "project_library";

/// Name of the setting that moves the shell after `bay create`.
const CD_AFTER_CREATE_SETTING: &str = "cd_after_create";

/// Name of the setting that moves the shell after `bay restore`.
const CD_AFTER_RESTORE_SETTING: &str = "cd_after_restore";

/// Name of the setting that moves the shell out of a bay `bay close` archived.
const CD_AFTER_CLOSE_SETTING: &str = "cd_after_close";

/// Name of the setting that holds the directory `bay close` moves the shell
/// into, as written in errors.
const CD_AFTER_CLOSE_TARGET_SETTING: &str = "cd_after_close_target";

/// The directory `bay close` moves the shell into when `cd_after_close_target`
/// is not set, written in the syntax a path setting accepts.
const DEFAULT_CD_AFTER_CLOSE_TARGET: &str = "~";

/// Name of the setting that decides whether `bay create` checks the installed
/// skill stubs.
const CHECK_INSTALLED_SKILLS_SETTING: &str = "check_installed_skills";

/// Suffix `bay config show` adds to a path it could not expand.
const UNEXPANDED: &str = " (unexpanded: HOME is not set to an absolute path)";

/// The comment block written at the top of a seeded configuration file.
const TEMPLATE: &str = "\
# Workbay user configuration.
#
# bay reads this file from $XDG_CONFIG_HOME/workbay/config.toml, falling back
# to ~/.config/workbay/config.toml when XDG_CONFIG_HOME is unset or is not an
# absolute path.
#
# Every setting is optional. A missing file, or a missing setting within it,
# means bay uses its default. Settings are added here as features land.
#
# The directory that holds bays. Defaults to ~/workbays. A leading ~ expands to
# the home directory; relative paths are rejected.
# workbays_root = \"~/workbays\"
#
# How many days bay prune keeps archived bays. Defaults to 30. It must be a
# positive whole number; --days overrides it for one run.
# archive_retention_days = 30
#
# Whether bay create moves the shell into the new bay, which needs the shell
# integration. Defaults to false, so the shell stays where it is. --cd and
# --no-cd override it for one run.
# cd_after_create = true
#
# Whether bay restore moves the shell into the restored bay, which needs the
# shell integration. Defaults to false, so a shell somewhere else stays where it
# is. A shell whose working directory is inside the archive entry follows the
# bay whether this is set or not, because the entry is renamed away. --cd and
# --no-cd override it for one run.
# cd_after_restore = true
#
# Whether bay close moves the shell out of a bay it archived from under the
# shell, which needs the shell integration. Defaults to true, so a shell left
# holding the archived bay is taken to cd_after_close_target. Setting it, rather
# than leaving the default in place, also makes the command warn when the shell
# cannot be moved. --cd and --no-cd override it for one run.
# cd_after_close = false
#
# The directory bay close moves the shell into when the bay it archived held the
# working directory. Defaults to ~, the home directory. A leading ~ expands to
# the home directory; relative paths are rejected.
# cd_after_close_target = \"~/scratch\"
#
# Whether bay create checks the skill stubs installed in ~/.agents and warns
# about each one that is not the stub bay bundles. Defaults to true, so a
# skill installed by another version is reported. It governs only that
# automatic check: bay skills list, status, get, install, update, and remove
# read and write the store whether it is set or not, because each of them was
# asked for directly.
# check_installed_skills = false
#
# Directories searched when bay add is given a project name instead of a URL,
# listed by bay projects, and refreshed by bay libraries update. Entries are
# searched in the order written and only their immediate children are
# considered, so a project is found at <path>/<name>. A leading ~ expands to the
# home directory; relative paths are rejected. Defaults to nowhere.
# [[project_library]]
# path = \"~/src\"
";

/// The user configuration with defaults applied.
///
/// A leading `~` is expanded when the home directory is available and kept as
/// written when it is not, so reading the configuration never fails because
/// the home directory cannot be resolved. Commands that need a directory call
/// [`Config::absolute_workbays_root`].
///
/// Every setting holds its effective value, and [`Config::is_set`] reports
/// whether the file named it. That distinction matters for
/// `cd_after_close`, whose default moves the shell but says nothing when it
/// cannot, and it is what `bay config show` reports for every setting.
#[derive(Debug)]
pub struct Config {
    workbays_root: PathBuf,
    archive_retention_days: u64,
    project_library: Vec<PathBuf>,
    cd_after_create: bool,
    cd_after_restore: bool,
    cd_after_close: bool,
    cd_after_close_target: PathBuf,
    check_installed_skills: bool,
    set: BTreeSet<Setting>,
}

impl Config {
    /// The directory that holds bays, as an absolute path.
    ///
    /// Fails when the setting still needs the home directory to expand it, so
    /// a command that creates directories reports the environment problem
    /// rather than writing next to the working directory. A value that is not
    /// absolute can only be an unexpanded `~`, because loading rejects every
    /// other relative form.
    pub fn absolute_workbays_root(&self) -> Result<&Path, Error> {
        if self.workbays_root.is_absolute() {
            Ok(&self.workbays_root)
        } else {
            Err(Error::NoHomeForSetting {
                setting: WORKBAYS_ROOT_SETTING,
            })
        }
    }

    /// How many days archived bays are kept before `bay prune` removes them.
    ///
    /// A `--days` flag overrides it for one run.
    pub fn archive_retention_days(&self) -> u64 {
        self.archive_retention_days
    }

    /// Whether `bay create` moves the shell into the bay it created.
    ///
    /// This is a preference rather than a capability: a run without the shell
    /// integration still creates the bay and warns that the shell did not move.
    /// A flag on the command line overrides it for that run.
    pub fn cd_after_create(&self) -> bool {
        self.cd_after_create
    }

    /// Whether `bay restore` moves the shell into the bay it restored.
    ///
    /// This is a preference rather than a capability: a run without the shell
    /// integration still restores the bay and warns that the shell did not
    /// move. A flag on the command line overrides it for that run.
    ///
    /// It governs a shell that was not standing in the archive entry. One that
    /// was follows the bay regardless, because the restore renames the
    /// directory the shell holds.
    pub fn cd_after_restore(&self) -> bool {
        self.cd_after_restore
    }

    /// What `bay close` does about a shell it leaves holding an archived bay.
    ///
    /// This is a preference rather than a capability, like the other two: a
    /// run without the shell integration still archives the bay and warns that
    /// the working directory now points into the archive. A flag on the command
    /// line overrides it for that run.
    pub fn cd_after_close(&self) -> CloseMove {
        if !self.cd_after_close {
            CloseMove::Declined
        } else if self.is_set(Setting::CdAfterClose) {
            CloseMove::Requested
        } else {
            CloseMove::Default
        }
    }

    /// The directory `bay close` moves the shell into, as written.
    ///
    /// A `~` that could not be expanded at load time is kept as written, which
    /// a shell still understands even though this process cannot resolve it.
    pub fn cd_after_close_target(&self) -> &Path {
        &self.cd_after_close_target
    }

    /// The directory `bay close` moves the shell into, as an absolute path.
    ///
    /// Fails for the same reason [`Config::absolute_workbays_root`] does, and
    /// a command reports the problem rather than leaving the shell inside the
    /// archive without saying where it belongs.
    pub fn absolute_cd_after_close_target(&self) -> Result<&Path, Error> {
        if self.cd_after_close_target.is_absolute() {
            Ok(&self.cd_after_close_target)
        } else {
            Err(Error::NoHomeForSetting {
                setting: CD_AFTER_CLOSE_TARGET_SETTING,
            })
        }
    }

    /// Whether `bay create` checks the skill stubs installed in the default
    /// store and warns about each one that is not the bundled stub.
    ///
    /// It governs only that automatic check. The `bay skills` subcommands read
    /// and write the store whatever it says, because each of them was asked for
    /// directly, and `bay skills status` always reports what is installed.
    pub fn check_installed_skills(&self) -> bool {
        self.check_installed_skills
    }

    /// Whether the configuration file named a setting, rather than leaving it
    /// to the default.
    pub fn is_set(&self, setting: Setting) -> bool {
        self.set.contains(&setting)
    }

    /// The directories projects are looked up in, in the order they are
    /// searched.
    ///
    /// Fails for the same reason [`Config::absolute_workbays_root`] does. An
    /// empty list means no library is searched.
    pub fn absolute_project_library(&self) -> Result<&[PathBuf], Error> {
        if self.project_library.iter().all(|path| path.is_absolute()) {
            Ok(&self.project_library)
        } else {
            Err(Error::NoHomeForSetting {
                setting: PROJECT_LIBRARY_SETTING,
            })
        }
    }
}

/// What the configuration says about moving the shell out of a bay that
/// `bay close` archived from under it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseMove {
    /// Nothing asked for the move, so the default applies: the shell is moved
    /// when it would be left in the archive, and nothing is reported when it
    /// cannot be.
    Default,
    /// The configuration asked for the move, which makes a shell that cannot
    /// be moved worth reporting.
    Requested,
    /// The configuration declined the move, so the shell is warned about the
    /// archive it now holds rather than being moved out of it.
    Declined,
}

/// A setting the configuration file can name, in the order `bay config show`
/// reports them.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Setting {
    WorkbaysRoot,
    ArchiveRetentionDays,
    ProjectLibrary,
    CdAfterCreate,
    CdAfterRestore,
    CdAfterClose,
    CdAfterCloseTarget,
    CheckInstalledSkills,
}

impl Setting {
    /// The setting's name as the file and `bay config show` write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::WorkbaysRoot => WORKBAYS_ROOT_SETTING,
            Self::ArchiveRetentionDays => ARCHIVE_RETENTION_DAYS_SETTING,
            Self::ProjectLibrary => PROJECT_LIBRARY_SETTING,
            Self::CdAfterCreate => CD_AFTER_CREATE_SETTING,
            Self::CdAfterRestore => CD_AFTER_RESTORE_SETTING,
            Self::CdAfterClose => CD_AFTER_CLOSE_SETTING,
            Self::CdAfterCloseTarget => CD_AFTER_CLOSE_TARGET_SETTING,
            Self::CheckInstalledSkills => CHECK_INSTALLED_SKILLS_SETTING,
        }
    }
}

/// Every setting, in the order `bay config show` reports them.
const SETTINGS: [Setting; 8] = [
    Setting::WorkbaysRoot,
    Setting::ArchiveRetentionDays,
    Setting::ProjectLibrary,
    Setting::CdAfterCreate,
    Setting::CdAfterRestore,
    Setting::CdAfterClose,
    Setting::CdAfterCloseTarget,
    Setting::CheckInstalledSkills,
];

/// The configuration file's contents, before defaults are applied.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    workbays_root: Option<PathBuf>,
    archive_retention_days: Option<u64>,
    project_library: Option<Vec<FileSource>>,
    cd_after_create: Option<bool>,
    cd_after_restore: Option<bool>,
    cd_after_close: Option<bool>,
    cd_after_close_target: Option<PathBuf>,
    check_installed_skills: Option<bool>,
}

/// One project library, as written in the configuration file.
///
/// A table rather than a bare path, because each library gains properties of
/// its own as features land.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct FileSource {
    path: Option<PathBuf>,
}

/// A configuration and the file it was resolved from.
#[derive(Debug)]
pub struct Resolved {
    /// The configuration. Defaults have been applied.
    pub config: Config,
    /// The file that was read, whether or not it existed.
    pub path: PathBuf,
    /// Whether the file existed. A missing file is not an error.
    pub present: bool,
}

impl Resolved {
    /// Renders the resolved configuration and its origin as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            path: String,
            present: bool,
            set: Vec<&'static str>,
            config: ConfigView<'a>,
        }

        #[derive(Serialize)]
        struct ConfigView<'a> {
            workbays_root: Cow<'a, str>,
            archive_retention_days: u64,
            project_library: Vec<Cow<'a, str>>,
            cd_after_create: bool,
            cd_after_restore: bool,
            cd_after_close: bool,
            cd_after_close_target: Cow<'a, str>,
            check_installed_skills: bool,
        }

        let view = View {
            path: self.path.to_string_lossy().into_owned(),
            present: self.present,
            set: SETTINGS
                .iter()
                .filter(|setting| self.config.is_set(**setting))
                .map(|setting| setting.name())
                .collect(),
            config: ConfigView {
                workbays_root: self.config.workbays_root.to_string_lossy(),
                archive_retention_days: self.config.archive_retention_days,
                project_library: self
                    .config
                    .project_library
                    .iter()
                    .map(|path| path.to_string_lossy())
                    .collect(),
                cd_after_create: self.config.cd_after_create,
                cd_after_restore: self.config.cd_after_restore,
                cd_after_close: self.config.cd_after_close,
                cd_after_close_target: self.config.cd_after_close_target.to_string_lossy(),
                check_installed_skills: self.config.check_installed_skills,
            },
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }

    /// Renders the resolved configuration and its origin for a person.
    ///
    /// Every setting is marked with whether the file named it or it came from
    /// the default, because a setting can mean something by its presence: a
    /// `cd_after_close` that was set reports a shell it could not move, and one
    /// left at the default does not.
    pub fn describe(&self) -> String {
        let mut out = format!("config file: {}", self.path.display());
        if !self.present {
            out.push_str(" (not found, using defaults)");
        }
        // One list of settings drives both forms, so the marker a person reads
        // and the names a tool reads cannot drift apart. The match is
        // exhaustive, so a setting added to the type has to be rendered here.
        for setting in SETTINGS {
            let label = self.label(setting);
            match setting {
                Setting::WorkbaysRoot => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.workbays_root.display()
                    ));
                    if !self.config.workbays_root.is_absolute() {
                        out.push_str(UNEXPANDED);
                    }
                }
                Setting::ArchiveRetentionDays => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.archive_retention_days
                    ));
                }
                Setting::ProjectLibrary => {
                    if self.config.project_library.is_empty() {
                        out.push_str(&format!("\n{label}: (none)"));
                    } else {
                        out.push_str(&format!("\n{label}:"));
                        for path in &self.config.project_library {
                            out.push_str(&format!("\n  - {}", path.display()));
                            if !path.is_absolute() {
                                out.push_str(UNEXPANDED);
                            }
                        }
                    }
                }
                Setting::CdAfterCreate => {
                    out.push_str(&format!("\n{label}: {}", self.config.cd_after_create));
                }
                Setting::CdAfterRestore => {
                    out.push_str(&format!("\n{label}: {}", self.config.cd_after_restore));
                }
                Setting::CdAfterClose => {
                    out.push_str(&format!("\n{label}: {}", self.config.cd_after_close));
                }
                Setting::CdAfterCloseTarget => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.cd_after_close_target.display()
                    ));
                    if !self.config.cd_after_close_target.is_absolute() {
                        out.push_str(UNEXPANDED);
                    }
                }
                Setting::CheckInstalledSkills => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.check_installed_skills
                    ));
                }
            }
        }

        out
    }

    /// A setting's name with where its value came from.
    fn label(&self, setting: Setting) -> String {
        format!(
            "{} ({})",
            setting.name(),
            if self.config.is_set(setting) {
                "set"
            } else {
                "default"
            }
        )
    }
}

/// A configuration file that was seeded.
#[derive(Debug)]
pub struct Seeded {
    /// The file that was created.
    pub path: PathBuf,
}

impl Seeded {
    /// Renders the seeded file as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View {
            path: String,
        }

        let view = View {
            path: self.path.to_string_lossy().into_owned(),
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }

    /// Renders the seeded file for a person.
    pub fn describe(&self) -> String {
        format!("created {}", self.path.display())
    }
}

/// The path of the user configuration file.
///
/// Honours `XDG_CONFIG_HOME`, ignoring it when it is not an absolute path as
/// the XDG base directory specification requires, and otherwise falls back to
/// `~/.config`.
pub fn path() -> Result<PathBuf, Error> {
    path_from(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"))
}

/// Reads the user configuration, applying defaults when the file is absent.
pub fn load() -> Result<Resolved, Error> {
    load_from(path()?, env::var_os("HOME"))
}

/// Writes a starter configuration file, refusing to overwrite an existing one.
pub fn seed() -> Result<Seeded, Error> {
    let path = path()?;
    seed_at(&path)?;
    Ok(Seeded { path })
}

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
fn resolve(file: FileConfig, home: Option<OsString>) -> Result<Config, Error> {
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

    Ok(Config {
        workbays_root,
        archive_retention_days,
        project_library,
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

fn path_from(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Result<PathBuf, Error> {
    let base = match absolute_directory(xdg_config_home) {
        Some(directory) => directory,
        None => match absolute_directory(home) {
            Some(home) => home.join(".config"),
            None => return Err(Error::NoConfigDirectory),
        },
    };

    Ok(base.join(APP_DIRECTORY).join(FILE_NAME))
}

fn load_from(path: PathBuf, home: Option<OsString>) -> Result<Resolved, Error> {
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

fn seed_at(path: &Path) -> Result<(), Error> {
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

    if let Err(source) = file.write_all(TEMPLATE.as_bytes()) {
        drop(file);
        // A partial file would make the next attempt fail as already existing.
        // A process killed mid-write still leaves one, and the template is
        // comments only, so a partial file still parses.
        let _ = fs::remove_file(path);
        return Err(write_error(source));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const HOME: &str = "/home/woba";

    fn path_in(directory: &Path) -> PathBuf {
        directory.join(APP_DIRECTORY).join(FILE_NAME)
    }

    fn home() -> Option<OsString> {
        Some(OsString::from(HOME))
    }

    fn write_config(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
        fs::write(path, text).expect("writes file");
    }

    #[test]
    fn xdg_config_home_is_used_when_absolute() {
        let path = path_from(
            Some(OsString::from("/xdg/config")),
            Some(OsString::from("/home/woba")),
        )
        .expect("resolves");

        assert_eq!(path, PathBuf::from("/xdg/config/workbay/config.toml"));
    }

    #[test]
    fn xdg_config_home_is_ignored_when_relative() {
        let path = path_from(
            Some(OsString::from("config")),
            Some(OsString::from("/home/woba")),
        )
        .expect("resolves");

        assert_eq!(
            path,
            PathBuf::from("/home/woba/.config/workbay/config.toml")
        );
    }

    #[test]
    fn xdg_config_home_is_ignored_when_empty() {
        let path =
            path_from(Some(OsString::new()), Some(OsString::from("/home/woba"))).expect("resolves");

        assert_eq!(
            path,
            PathBuf::from("/home/woba/.config/workbay/config.toml")
        );
    }

    #[test]
    fn home_is_used_when_xdg_config_home_is_unset() {
        let path = path_from(None, Some(OsString::from("/home/woba"))).expect("resolves");

        assert_eq!(
            path,
            PathBuf::from("/home/woba/.config/workbay/config.toml")
        );
    }

    #[test]
    fn home_is_ignored_when_empty() {
        let error = path_from(None, Some(OsString::new())).expect_err("fails");

        assert!(matches!(error, Error::NoConfigDirectory));
    }

    #[test]
    fn home_is_ignored_when_relative() {
        let error = path_from(None, Some(OsString::from("."))).expect_err("fails");

        assert!(matches!(error, Error::NoConfigDirectory));
    }

    #[test]
    fn missing_config_directory_is_an_error() {
        let error = path_from(None, None).expect_err("fails");

        assert!(matches!(error, Error::NoConfigDirectory));
    }

    #[test]
    fn absent_file_uses_the_default_root() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert!(!resolved.present);
        assert_eq!(resolved.path, path);
        assert_eq!(
            resolved.config.workbays_root,
            PathBuf::from(HOME).join("workbays")
        );
    }

    #[test]
    fn default_root_is_kept_unexpanded_without_a_usable_home() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        for unusable in [None, Some(OsString::new()), Some(OsString::from("."))] {
            let resolved = load_from(path.clone(), unusable).expect("loads");

            assert_eq!(resolved.config.workbays_root, PathBuf::from("~/workbays"));
            assert!(matches!(
                resolved.config.absolute_workbays_root(),
                Err(Error::NoHomeForSetting {
                    setting: WORKBAYS_ROOT_SETTING
                })
            ));
        }
    }

    #[test]
    fn configured_absolute_root_ignores_an_unusable_home() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"/mnt/workbays\"\n");

        let resolved = load_from(path, None).expect("loads");

        assert_eq!(
            resolved.config.absolute_workbays_root().expect("absolute"),
            Path::new("/mnt/workbays")
        );
    }

    #[test]
    fn configured_root_is_used_as_is() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"/mnt/workbays\"\n");

        let resolved = load_from(path, home()).expect("loads");

        assert_eq!(
            resolved.config.workbays_root,
            PathBuf::from("/mnt/workbays")
        );
    }

    #[test]
    fn tilde_in_a_configured_root_expands_against_home() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"~/bays\"\n");

        let resolved = load_from(path, home()).expect("loads");

        assert_eq!(
            resolved.config.workbays_root,
            PathBuf::from("/home/woba/bays")
        );
    }

    #[test]
    fn a_bare_tilde_is_the_home_directory() {
        let expanded =
            setting_path(PathBuf::from("~"), WORKBAYS_ROOT_SETTING, home()).expect("expands");

        assert_eq!(expanded, PathBuf::from(HOME));
        assert_eq!(
            expanded.as_os_str(),
            OsString::from(HOME),
            "a bare ~ gained a separator"
        );
    }

    #[test]
    fn tilde_is_kept_when_home_is_unusable() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"~/bays\"\n");

        let resolved = load_from(path, None).expect("loads");

        assert_eq!(resolved.config.workbays_root, PathBuf::from("~/bays"));
        assert!(matches!(
            resolved.config.absolute_workbays_root(),
            Err(Error::NoHomeForSetting {
                setting: WORKBAYS_ROOT_SETTING
            })
        ));
    }

    #[test]
    fn empty_root_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"\"\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathEmpty {
                setting: WORKBAYS_ROOT_SETTING
            }
        ));
    }

    #[test]
    fn tilde_user_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"~woba/bays\"\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathUnsupportedTilde {
                setting: WORKBAYS_ROOT_SETTING,
                ..
            }
        ));
    }

    #[test]
    fn relative_root_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"bays\"\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathNotAbsolute {
                setting: WORKBAYS_ROOT_SETTING,
                ..
            }
        ));
    }

    #[test]
    fn absent_configured_setting_falls_back_to_the_default_root() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "not_a_setting = \"value\"\n");

        let resolved = load_from(path, home()).expect("loads");

        assert!(resolved.present);
        assert_eq!(
            resolved.config.workbays_root,
            PathBuf::from(HOME).join("workbays")
        );
    }

    #[test]
    fn describe_names_the_resolved_root_and_an_empty_library() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert_eq!(
            resolved.describe(),
            format!(
                "config file: {} (not found, using defaults)\nworkbays_root (default): /home/woba/workbays\narchive_retention_days (default): 30\nproject_library (default): (none)\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): /home/woba\ncheck_installed_skills (default): true",
                path.display()
            )
        );
    }

    #[test]
    fn invalid_toml_names_the_file() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "this is not toml\n");

        let error = load_from(path.clone(), home()).expect_err("fails");

        match error {
            Error::ParseConfig { path: reported, .. } => assert_eq!(reported, path),
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn unreadable_file_is_an_error() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        fs::create_dir_all(&path).expect("creates a directory at the config path");

        let error = load_from(path.clone(), home()).expect_err("fails");

        assert!(matches!(error, Error::ReadConfig { path: reported, .. } if reported == path));
    }

    #[test]
    fn seeding_fails_when_the_directory_cannot_be_created() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        fs::write(directory.path().join(APP_DIRECTORY), "not a directory")
            .expect("writes a file where the directory belongs");

        let error = seed_at(&path).expect_err("fails");

        assert!(matches!(error, Error::WriteConfig { path: reported, .. } if reported == path));
    }

    #[test]
    fn seeded_file_loads_without_error() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        seed_at(&path).expect("seeds");
        assert_eq!(
            fs::read_to_string(&path).expect("reads the seeded file"),
            TEMPLATE
        );
        assert!(TEMPLATE.contains("workbays_root"));
        assert!(TEMPLATE.contains("archive_retention_days"));
        assert!(TEMPLATE.contains("[[project_library]]"));
        assert!(TEMPLATE.contains("cd_after_create"));
        assert!(TEMPLATE.contains("cd_after_restore"));
        assert!(TEMPLATE.contains("cd_after_close"));
        assert!(TEMPLATE.contains("cd_after_close_target"));
        assert!(TEMPLATE.contains("check_installed_skills"));

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert!(resolved.present);
        assert_eq!(
            resolved.to_json().expect("renders"),
            format!(
                "{{\n  \"path\": \"{}\",\n  \"present\": true,\n  \"set\": [],\n  \"config\": {{\n    \"workbays_root\": \"/home/woba/workbays\",\n    \"archive_retention_days\": 30,\n    \"project_library\": [],\n    \"cd_after_create\": false,\n    \"cd_after_restore\": false,\n    \"cd_after_close\": true,\n    \"cd_after_close_target\": \"/home/woba\",\n    \"check_installed_skills\": true\n  }}\n}}",
                path.display()
            )
        );
    }

    /// Whether an uncommented template line is a setting rather than prose.
    ///
    /// The template's prose is comment lines too, so only a line that starts a
    /// table or assigns a key can be uncommented and parsed.
    fn is_setting(line: &str) -> bool {
        if line.starts_with("[[") {
            return true;
        }

        match line.split_once('=') {
            Some((key, _)) => {
                let key = key.trim();
                !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            }
            None => false,
        }
    }

    #[test]
    fn every_example_in_the_seeded_file_is_read_as_the_setting_it_documents() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        seed_at(&path).expect("seeds");

        // Uncommenting every example is how a person starts from the seeded file.
        // A key written below a table would be read as part of that table and be
        // silently ignored, so the examples are read back as the settings they
        // name. It transforms what seeding wrote, so the file a person starts
        // from is the file under test.
        let seeded = fs::read_to_string(&path).expect("reads the seeded file");
        let uncommented: String = seeded
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(setting) if is_setting(setting) => setting,
                _ => line,
            })
            .map(|line| format!("{line}\n"))
            .collect();

        for example in [
            "workbays_root = \"~/workbays\"",
            "archive_retention_days = 30",
            "cd_after_create = true",
            "cd_after_restore = true",
            "cd_after_close = false",
            "cd_after_close_target = \"~/scratch\"",
            "check_installed_skills = false",
            "[[project_library]]",
            "path = \"~/src\"",
        ] {
            // The whole line, because a line that was left commented still holds
            // the example after its `# ` prefix.
            assert!(
                uncommented.lines().any(|line| line == example),
                "{example} was not uncommented, so nothing here checks it"
            );
        }
        write_config(&path, &uncommented);

        let resolved = load_from(path, home()).expect("loads");

        // Neither of these is a default, so both prove the examples were read
        // rather than fallen back to from a key in the wrong table.
        assert!(resolved.config.is_set(Setting::ArchiveRetentionDays));
        assert_eq!(resolved.config.archive_retention_days(), 30);
        assert!(resolved.config.cd_after_create());
        assert!(resolved.config.cd_after_restore());
        assert_eq!(
            resolved
                .config
                .absolute_project_library()
                .expect("absolute"),
            [PathBuf::from(HOME).join("src")]
        );
        assert_eq!(resolved.config.cd_after_close(), CloseMove::Declined);
        assert_eq!(
            resolved
                .config
                .absolute_cd_after_close_target()
                .expect("absolute"),
            PathBuf::from(HOME).join("scratch")
        );
        assert!(!resolved.config.check_installed_skills());
    }

    #[cfg(unix)]
    #[test]
    fn json_output_replaces_paths_that_are_not_text() {
        use std::os::unix::ffi::OsStrExt;

        let resolved = Resolved {
            config: Config {
                workbays_root: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/bays")),
                archive_retention_days: 30,
                project_library: vec![PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/src"))],
                cd_after_create: false,
                cd_after_restore: false,
                cd_after_close: true,
                cd_after_close_target: PathBuf::from(std::ffi::OsStr::from_bytes(
                    b"/tmp/\xff/home",
                )),
                check_installed_skills: true,
                set: BTreeSet::new(),
            },
            path: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/config.toml")),
            present: true,
        };

        let json = resolved.to_json().expect("renders");

        assert!(json.contains("/tmp/\u{fffd}/config.toml"), "{json}");
        assert!(json.contains("/tmp/\u{fffd}/bays"), "{json}");
        assert!(json.contains("/tmp/\u{fffd}/src"), "{json}");
        assert!(json.contains("/tmp/\u{fffd}/home"), "{json}");
    }

    #[test]
    fn seeding_refuses_to_overwrite() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        seed_at(&path).expect("seeds");
        let error = seed_at(&path).expect_err("refuses");

        assert!(matches!(error, Error::ConfigExists { path: reported } if reported == path));
    }

    #[test]
    fn absent_library_is_empty() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path, home()).expect("loads");

        assert!(
            resolved
                .config
                .absolute_project_library()
                .expect("resolves")
                .is_empty()
        );
    }

    #[test]
    fn library_entries_keep_the_order_they_are_written_in() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(
            &path,
            "[[project_library]]\npath = \"/mnt/second\"\n\n[[project_library]]\npath = \"~/first\"\n",
        );

        let resolved = load_from(path, home()).expect("loads");

        assert_eq!(
            resolved
                .config
                .absolute_project_library()
                .expect("resolves"),
            [
                PathBuf::from("/mnt/second"),
                PathBuf::from("/home/woba/first")
            ]
        );
    }

    #[test]
    fn library_entry_without_a_path_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(
            &path,
            "[[project_library]]\npath = \"/mnt/first\"\n\n[[project_library]]\nname = \"second\"\n",
        );

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathMissing {
                setting: PROJECT_LIBRARY_SETTING,
                number: 2
            }
        ));
    }

    #[test]
    fn library_entry_relative_path_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "[[project_library]]\npath = \"src\"\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathNotAbsolute {
                setting: PROJECT_LIBRARY_SETTING,
                ..
            }
        ));
    }

    #[test]
    fn library_entry_tilde_is_kept_when_home_is_unusable() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "[[project_library]]\npath = \"~/src\"\n");

        let resolved = load_from(path, None).expect("loads");

        assert!(matches!(
            resolved.config.absolute_project_library(),
            Err(Error::NoHomeForSetting {
                setting: PROJECT_LIBRARY_SETTING
            })
        ));
    }

    #[test]
    fn describe_lists_the_library_in_order() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(
            &path,
            "[[project_library]]\npath = \"/mnt/first\"\n\n[[project_library]]\npath = \"~/second\"\n",
        );

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert_eq!(
            resolved.describe(),
            format!(
                "config file: {}\nworkbays_root (default): /home/woba/workbays\narchive_retention_days (default): 30\nproject_library (set):\n  - /mnt/first\n  - /home/woba/second\ncd_after_create (default): false\ncd_after_restore (default): false\ncd_after_close (default): true\ncd_after_close_target (default): /home/woba\ncheck_installed_skills (default): true",
                path.display()
            )
        );
    }

    #[test]
    fn json_lists_the_library() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "[[project_library]]\npath = \"/mnt/first\"\n");

        let resolved = load_from(path, home()).expect("loads");
        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value["config"]["project_library"],
            serde_json::json!(["/mnt/first"])
        );
    }

    #[test]
    fn creating_leaves_the_shell_alone_by_default() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path, home()).expect("loads");

        assert!(!resolved.config.cd_after_create());
    }

    #[test]
    fn a_configured_create_moves_the_shell() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_create = true\n");

        let resolved = load_from(path, home()).expect("loads");

        assert!(resolved.config.cd_after_create());
    }

    #[test]
    fn a_configured_create_is_reported_by_both_forms() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_create = true\n");

        let resolved = load_from(path.clone(), home()).expect("loads");
        assert!(
            resolved
                .describe()
                .contains("\ncd_after_create (set): true\n")
        );

        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
        assert_eq!(value["config"]["cd_after_create"], serde_json::json!(true));
    }

    #[test]
    fn creating_checks_the_installed_skills_by_default() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path, home()).expect("loads");

        assert!(resolved.config.check_installed_skills());
        assert!(!resolved.config.is_set(Setting::CheckInstalledSkills));
    }

    #[test]
    fn a_configured_create_leaves_the_installed_skills_alone() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "check_installed_skills = false\n");

        let resolved = load_from(path, home()).expect("loads");

        assert!(!resolved.config.check_installed_skills());
        assert!(resolved.config.is_set(Setting::CheckInstalledSkills));
    }

    #[test]
    fn a_configured_skill_check_is_reported_by_both_forms() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "check_installed_skills = false\n");

        let resolved = load_from(path.clone(), home()).expect("loads");
        assert!(
            resolved
                .describe()
                .ends_with("\ncheck_installed_skills (set): false")
        );

        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
        assert_eq!(
            value["config"]["check_installed_skills"],
            serde_json::json!(false)
        );
        assert_eq!(value["set"], serde_json::json!(["check_installed_skills"]));
    }

    #[test]
    fn restoring_leaves_the_shell_alone_by_default() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path, home()).expect("loads");

        assert!(!resolved.config.cd_after_restore());
    }

    #[test]
    fn a_configured_restore_moves_the_shell() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_restore = true\n");

        let resolved = load_from(path, home()).expect("loads");

        assert!(resolved.config.cd_after_restore());
    }

    #[test]
    fn a_configured_restore_is_reported_by_both_forms() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_restore = true\n");

        let resolved = load_from(path.clone(), home()).expect("loads");
        assert!(
            resolved
                .describe()
                .contains("\ncd_after_restore (set): true\n")
        );

        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
        assert_eq!(value["config"]["cd_after_restore"], serde_json::json!(true));
    }

    #[test]
    fn closing_moves_the_shell_by_default_without_reporting_it() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path, home()).expect("loads");

        assert_eq!(resolved.config.cd_after_close(), CloseMove::Default);
        assert!(!resolved.config.is_set(Setting::CdAfterClose));
        assert_eq!(
            resolved
                .config
                .absolute_cd_after_close_target()
                .expect("absolute"),
            Path::new(HOME)
        );
    }

    #[test]
    fn a_configured_close_moves_the_shell_and_reports_a_shell_it_cannot_move() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close = true\n");

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert_eq!(resolved.config.cd_after_close(), CloseMove::Requested);
        assert!(resolved.config.is_set(Setting::CdAfterClose));
        assert!(
            resolved
                .describe()
                .contains("\ncd_after_close (set): true\n")
        );
    }

    #[test]
    fn a_declined_close_leaves_the_shell_where_it_is() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close = false\n");

        let resolved = load_from(path, home()).expect("loads");

        assert_eq!(resolved.config.cd_after_close(), CloseMove::Declined);
        assert!(
            resolved
                .describe()
                .contains("\ncd_after_close (set): false\n")
        );
    }

    #[test]
    fn a_configured_target_does_not_ask_for_the_move() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close_target = \"/mnt/scratch\"\n");

        let resolved = load_from(path, home()).expect("loads");

        // Naming a destination says where to go, not that a shell which cannot
        // be moved is worth reporting, so the default reporting stands.
        assert_eq!(resolved.config.cd_after_close(), CloseMove::Default);
        assert!(resolved.config.is_set(Setting::CdAfterCloseTarget));
        assert!(!resolved.config.is_set(Setting::CdAfterClose));
    }

    #[test]
    fn a_configured_close_target_expands_a_tilde() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close_target = \"~/scratch\"\n");

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert_eq!(
            resolved
                .config
                .absolute_cd_after_close_target()
                .expect("absolute"),
            PathBuf::from(HOME).join("scratch")
        );
        assert!(
            resolved
                .describe()
                .contains(&format!("\ncd_after_close_target (set): {HOME}/scratch"))
        );
    }

    #[test]
    fn a_close_target_that_cannot_be_expanded_keeps_the_tilde_it_was_written_with() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close_target = \"~/scratch\"\n");

        let resolved = load_from(path, None).expect("loads");

        assert_eq!(
            resolved.config.cd_after_close_target(),
            PathBuf::from("~/scratch")
        );
        assert!(matches!(
            resolved.config.absolute_cd_after_close_target(),
            Err(Error::NoHomeForSetting {
                setting: CD_AFTER_CLOSE_TARGET_SETTING
            })
        ));
        assert!(
            resolved.describe().contains(
                "\ncd_after_close_target (set): ~/scratch (unexpanded: HOME is not set to an absolute path)\n"
            ),
            "{}",
            resolved.describe()
        );
    }

    #[test]
    fn a_relative_close_target_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close_target = \"scratch\"\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathNotAbsolute {
                setting: CD_AFTER_CLOSE_TARGET_SETTING,
                ..
            }
        ));
    }

    #[test]
    fn an_empty_close_target_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "cd_after_close_target = \"\"\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingPathEmpty {
                setting: CD_AFTER_CLOSE_TARGET_SETTING
            }
        ));
    }

    #[test]
    fn describe_matches_each_value_with_where_it_came_from() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "workbays_root = \"/mnt/workbays\"\n");

        let resolved = load_from(path, home()).expect("loads");
        let described = resolved.describe();

        assert!(
            described.contains("\nworkbays_root (set): /mnt/workbays\n"),
            "{described}"
        );
        assert!(
            described.contains("\nproject_library (default): (none)\n"),
            "{described}"
        );
    }

    #[test]
    fn the_json_names_the_settings_the_file_set() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(
            &path,
            "workbays_root = \"/mnt/workbays\"\ncd_after_close = false\n",
        );

        let resolved = load_from(path, home()).expect("loads");
        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value["set"],
            serde_json::json!(["workbays_root", "cd_after_close"])
        );
    }

    #[test]
    fn the_set_marker_and_the_json_list_the_same_settings() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(
            &path,
            "workbays_root = \"/mnt/workbays\"\ncd_after_close = false\n[[project_library]]\npath = \"/mnt/src\"\n",
        );

        let resolved = load_from(path, home()).expect("loads");
        let described = resolved.describe();
        let marked: Vec<&str> = described
            .lines()
            .filter_map(|line| line.split_once(':'))
            .filter_map(|(label, _)| label.strip_suffix(" (set)"))
            .collect();
        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
        let named: Vec<&str> = value["set"]
            .as_array()
            .expect("an array")
            .iter()
            .map(|name| name.as_str().expect("a name"))
            .collect();

        assert_eq!(
            marked,
            ["workbays_root", "project_library", "cd_after_close"]
        );
        assert_eq!(marked, named);
    }

    #[test]
    fn every_setting_has_a_place_in_the_report() {
        for setting in SETTINGS {
            assert!(
                SETTINGS.iter().filter(|other| **other == setting).count() == 1,
                "{} appears more than once in SETTINGS",
                setting.name()
            );
        }

        assert!(
            SETTINGS.windows(2).all(|pair| pair[0] < pair[1]),
            "SETTINGS is not in the order bay config show reports"
        );
    }

    #[test]
    fn archive_retention_days_defaults_to_thirty_days() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert_eq!(resolved.config.archive_retention_days(), 30);
        assert!(!resolved.config.is_set(Setting::ArchiveRetentionDays));
        assert!(
            resolved
                .describe()
                .contains("\narchive_retention_days (default): 30\n"),
            "{}",
            resolved.describe()
        );
    }

    #[test]
    fn a_configured_archive_retention_is_reported_by_both_forms() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "archive_retention_days = 14\n");

        let resolved = load_from(path, home()).expect("loads");

        assert_eq!(resolved.config.archive_retention_days(), 14);
        assert!(resolved.config.is_set(Setting::ArchiveRetentionDays));
        assert!(
            resolved
                .describe()
                .contains("\narchive_retention_days (set): 14\n"),
            "{}",
            resolved.describe()
        );
        let value: serde_json::Value =
            serde_json::from_str(&resolved.to_json().expect("renders")).expect("parses");
        assert_eq!(value["set"], serde_json::json!(["archive_retention_days"]));
        assert_eq!(
            value["config"]["archive_retention_days"],
            serde_json::json!(14)
        );
    }

    #[test]
    fn a_zero_archive_retention_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "archive_retention_days = 0\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(
            error,
            Error::SettingDaysNotPositive {
                setting: ARCHIVE_RETENTION_DAYS_SETTING
            }
        ));
        assert_eq!(
            error.to_string(),
            "archive_retention_days must be a positive number of days"
        );
    }

    #[test]
    fn a_negative_archive_retention_is_rejected() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "archive_retention_days = -1\n");

        let error = load_from(path, home()).expect_err("fails");

        assert!(matches!(error, Error::ParseConfig { .. }));
    }

    #[test]
    fn an_emptied_library_is_reported_as_set() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        write_config(&path, "project_library = []\n");

        let resolved = load_from(path.clone(), home()).expect("loads");

        assert!(resolved.config.is_set(Setting::ProjectLibrary));
        assert!(
            resolved
                .describe()
                .contains("\nproject_library (set): (none)\n")
        );
    }
}
