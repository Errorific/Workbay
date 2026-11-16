//! Errors reported by `bay`.

use std::io;
use std::path::PathBuf;

use crate::bay::MAX_SLUG_LENGTH;

/// A failure that `bay` reports to the user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Neither `XDG_CONFIG_HOME` nor `HOME` is set to an absolute path, so the
    /// configuration file has no predictable location.
    #[error("cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME")]
    NoConfigDirectory,

    /// The configuration file exists but could not be read.
    #[error("reading config file {}: {source}", path.display())]
    ReadConfig {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The configuration file was read but is not valid TOML.
    #[error("parsing config file {}: {source}", path.display())]
    ParseConfig {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    /// A path setting is empty.
    #[error("{setting} must not be empty")]
    SettingPathEmpty { setting: &'static str },

    /// A path setting is relative, so it would resolve against the working
    /// directory, which is a bay that a later command may archive.
    #[error("{setting} must be an absolute path: {}", path.display())]
    SettingPathNotAbsolute {
        setting: &'static str,
        path: PathBuf,
    },

    /// A path setting uses a `~user` form, which `bay` does not expand.
    #[error("{setting} supports a leading ~, not ~user: {}", path.display())]
    SettingPathUnsupportedTilde {
        setting: &'static str,
        path: PathBuf,
    },

    /// A path setting starts with `~` but the home directory cannot be
    /// resolved, so the path cannot be used.
    #[error("{setting} uses ~ but HOME is not set to an absolute path")]
    NoHomeForSetting { setting: &'static str },

    /// Seeding the configuration would overwrite a file that is already there.
    #[error("config file {} already exists", path.display())]
    ConfigExists { path: PathBuf },

    /// The configuration file could not be created or written.
    #[error("writing config file {}: {source}", path.display())]
    WriteConfig {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A slug cannot be used as a bay directory name.
    #[error(
        "invalid slug \"{slug}\": use lowercase letters, digits and hyphens, starting and ending with a letter or digit, at most {MAX_SLUG_LENGTH} characters"
    )]
    InvalidSlug { slug: String },

    /// A bay already occupies the path, or something else does.
    #[error("cannot create a bay at {}: already exists", path.display())]
    BayExists { path: PathBuf },

    /// The directory that holds bays could not be created.
    #[error("creating workbays directory {}: {source}", path.display())]
    CreateWorkbaysRoot {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay's directory could not be created.
    #[error("creating bay {}: {source}", path.display())]
    CreateBay {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay's manifest could not be written.
    #[error("writing manifest {}: {source}", path.display())]
    WriteManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A value could not be rendered as JSON.
    #[error("rendering JSON: {0}")]
    Json(#[from] serde_json::Error),
}
