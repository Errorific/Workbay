//! The user configuration: where it lives, how it is loaded, and how a starter
//! file is seeded.
mod resolve;

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::env;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Error;

pub(crate) use resolve::setting_path;
use resolve::{load_from, path_from, seed_at};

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

/// Name of the setting that holds how many projects `bay libraries update`
/// works on at once.
const LIBRARY_UPDATE_THREADS_SETTING: &str = "library_update_threads";

/// How many projects `bay libraries update` works on at once when
/// `library_update_threads` is not set.
const DEFAULT_LIBRARY_UPDATE_THREADS: usize = 5;

/// Name of the setting that holds how many failed projects `bay libraries
/// update` allows before it stops starting new ones.
const LIBRARY_UPDATE_FAILURE_THRESHOLD_SETTING: &str = "library_update_failure_threshold";

/// How many failed projects `bay libraries update` allows before stopping
/// when `library_update_failure_threshold` is not set.
const DEFAULT_LIBRARY_UPDATE_FAILURE_THRESHOLD: usize = 4;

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
# How many projects bay libraries update refreshes at once. Defaults to 5. It
# must be a positive whole number; --threads overrides it for one run.
# library_update_threads = 5
#
# How many failed projects bay libraries update allows before it stops starting
# new projects. Defaults to 4. It must be a positive whole number;
# --continue-on-failure disables the abort for one run.
# library_update_failure_threshold = 4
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
    library_update_threads: usize,
    library_update_failure_threshold: usize,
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

    /// How many projects `bay libraries update` works on at once.
    ///
    /// A `--threads` flag overrides it for one run.
    pub fn library_update_threads(&self) -> usize {
        self.library_update_threads
    }

    /// How many failed projects `bay libraries update` allows before it stops
    /// starting new ones.
    ///
    /// A `--continue-on-failure` flag disables the abort for one run.
    pub fn library_update_failure_threshold(&self) -> usize {
        self.library_update_failure_threshold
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
    LibraryUpdateThreads,
    LibraryUpdateFailureThreshold,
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
            Self::LibraryUpdateThreads => LIBRARY_UPDATE_THREADS_SETTING,
            Self::LibraryUpdateFailureThreshold => LIBRARY_UPDATE_FAILURE_THRESHOLD_SETTING,
            Self::CdAfterCreate => CD_AFTER_CREATE_SETTING,
            Self::CdAfterRestore => CD_AFTER_RESTORE_SETTING,
            Self::CdAfterClose => CD_AFTER_CLOSE_SETTING,
            Self::CdAfterCloseTarget => CD_AFTER_CLOSE_TARGET_SETTING,
            Self::CheckInstalledSkills => CHECK_INSTALLED_SKILLS_SETTING,
        }
    }
}

/// Every setting, in the order `bay config show` reports them.
const SETTINGS: [Setting; 10] = [
    Setting::WorkbaysRoot,
    Setting::ArchiveRetentionDays,
    Setting::ProjectLibrary,
    Setting::LibraryUpdateThreads,
    Setting::LibraryUpdateFailureThreshold,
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
    library_update_threads: Option<usize>,
    library_update_failure_threshold: Option<usize>,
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
            library_update_threads: usize,
            library_update_failure_threshold: usize,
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
                library_update_threads: self.config.library_update_threads,
                library_update_failure_threshold: self.config.library_update_failure_threshold,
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
                        display_path(&self.config.workbays_root)
                    ));
                }
                Setting::ArchiveRetentionDays => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.archive_retention_days
                    ));
                }
                Setting::ProjectLibrary => {
                    out.push_str(&format!("\n{label}:"));
                    self.describe_project_library(&mut out);
                }
                Setting::LibraryUpdateThreads => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.library_update_threads
                    ));
                }
                Setting::LibraryUpdateFailureThreshold => {
                    out.push_str(&format!(
                        "\n{label}: {}",
                        self.config.library_update_failure_threshold
                    ));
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
                        display_path(&self.config.cd_after_close_target)
                    ));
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

    fn describe_project_library(&self, out: &mut String) {
        if self.config.project_library.is_empty() {
            out.push_str(" (none)");
            return;
        }
        for path in &self.config.project_library {
            out.push_str(&format!("\n  - {}", display_path(path)));
        }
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

fn display_path(path: &Path) -> String {
    if path.is_absolute() {
        path.display().to_string()
    } else {
        format!("{}{UNEXPANDED}", path.display())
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

#[cfg(test)]
mod tests;
