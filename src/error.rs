//! Errors reported by `bay`.

use std::io;
use std::path::PathBuf;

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

    /// A value could not be rendered as JSON.
    #[error("rendering JSON: {0}")]
    Json(#[from] serde_json::Error),
}
