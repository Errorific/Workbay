//! The user configuration: where it lives, how it is loaded, and how a starter
//! file is seeded.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Error;

/// Directory below the user's configuration directory that holds `bay`'s
/// configuration.
const APP_DIRECTORY: &str = "workbay";

/// File name of the configuration within [`APP_DIRECTORY`].
const FILE_NAME: &str = "config.toml";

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
";

/// User configuration, as read from the configuration file.
///
/// Unknown fields are ignored rather than rejected, so a newer configuration
/// file does not break an older binary. Every field is optional, so an empty
/// file loads the same as a missing one.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {}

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
            config: &'a Config,
        }

        let view = View {
            path: self.path.to_string_lossy().into_owned(),
            present: self.present,
            config: &self.config,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }

    /// Renders the resolved configuration and its origin for a person.
    pub fn describe(&self) -> String {
        let mut out = format!("config file: {}", self.path.display());
        if !self.present {
            out.push_str(" (not found, using defaults)");
        }
        out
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
    load_from(path()?)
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

fn load_from(path: PathBuf) -> Result<Resolved, Error> {
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(Resolved {
                config: Config::default(),
                path,
                present: false,
            });
        }
        Err(source) => return Err(Error::ReadConfig { path, source }),
    };

    let config = toml::from_str(&text).map_err(|source| Error::ParseConfig {
        path: path.clone(),
        source,
    })?;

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

    fn path_in(directory: &Path) -> PathBuf {
        directory.join(APP_DIRECTORY).join(FILE_NAME)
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
    fn absent_file_loads_defaults() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        let resolved = load_from(path.clone()).expect("loads");

        assert!(!resolved.present);
        assert_eq!(resolved.path, path);
    }

    #[test]
    fn empty_file_loads_defaults() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
        fs::write(&path, "").expect("writes file");

        let resolved = load_from(path.clone()).expect("loads");

        assert!(resolved.present);
        assert_eq!(resolved.path, path);
        assert!(
            resolved
                .describe()
                .starts_with(&format!("config file: {}", path.display())),
            "describe names the file"
        );
    }

    #[test]
    fn unknown_settings_are_ignored() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
        fs::write(&path, "not_a_setting = \"value\"\n").expect("writes file");

        let resolved = load_from(path).expect("loads");

        assert!(resolved.present);
    }

    #[test]
    fn invalid_toml_names_the_file() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());
        fs::create_dir_all(path.parent().expect("has parent")).expect("creates directory");
        fs::write(&path, "this is not toml\n").expect("writes file");

        let error = load_from(path.clone()).expect_err("fails");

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

        let error = load_from(path.clone()).expect_err("fails");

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

        let resolved = load_from(path.clone()).expect("loads");

        assert!(resolved.present);
        assert_eq!(
            resolved.to_json().expect("renders"),
            format!(
                "{{\n  \"path\": \"{}\",\n  \"present\": true,\n  \"config\": {{}}\n}}",
                path.display()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn json_output_replaces_a_path_that_is_not_text() {
        use std::os::unix::ffi::OsStrExt;

        let resolved = Resolved {
            config: Config::default(),
            path: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff/config.toml")),
            present: true,
        };

        let json = resolved.to_json().expect("renders");

        assert!(json.contains("/tmp/\u{fffd}/config.toml"), "{json}");
    }

    #[test]
    fn seeding_refuses_to_overwrite() {
        let directory = TempDir::new().expect("temp dir");
        let path = path_in(directory.path());

        seed_at(&path).expect("seeds");
        let error = seed_at(&path).expect_err("refuses");

        assert!(matches!(error, Error::ConfigExists { path: reported } if reported == path));
    }
}
