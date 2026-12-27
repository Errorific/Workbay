use std::env;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use toml::Table;

use crate::error::Error;

use super::resolve::resolve;
use super::{FileConfig, template};

/// A configuration file rendered from the current template, without writing
/// it anywhere.
#[derive(Debug)]
pub struct Rendered {
    /// The complete configuration file text.
    pub config: String,
}

impl Rendered {
    /// Renders the updated configuration as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            config: &'a str,
        }

        let view = View {
            config: &self.config,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }
}

/// A configuration file that was written from the current template.
#[derive(Debug)]
pub struct Updated {
    /// The file that was written.
    pub path: PathBuf,
}

impl Updated {
    /// Renders the written file as JSON.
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

    /// Renders the written file for a person.
    pub fn describe(&self) -> String {
        format!("updated {}", self.path.display())
    }
}

/// Renders the user configuration from the current template, keeping the
/// settings its file names.
pub fn render_update() -> Result<Rendered, Error> {
    let source = super::path()?;
    let text = read_source(&source)?;
    let home = env::var_os("HOME");
    let file = toml::from_str::<FileConfig>(&text).map_err(|error| Error::ParseConfig {
        path: source.clone(),
        source: error,
    })?;
    let _ = resolve(file, home)?;

    let mut table = toml::from_str::<Table>(&text).map_err(|error| Error::ParseConfig {
        path: source,
        source: error,
    })?;
    let config = template::render(&mut table)?;

    Ok(Rendered { config })
}

/// Rewrites the user configuration from the current template.
pub fn update() -> Result<Updated, Error> {
    let target = super::path()?;
    refuse_symlink(&target)?;
    let rendered = render_update()?;
    write_config(&target, &rendered.config)?;

    Ok(Updated { path: target })
}

/// Writes the user configuration from the current template to `target`.
pub fn update_to(target: &Path) -> Result<Updated, Error> {
    refuse_symlink(target)?;
    let rendered = render_update()?;
    write_config(target, &rendered.config)?;

    Ok(Updated {
        path: target.to_path_buf(),
    })
}

fn read_source(path: &Path) -> Result<String, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Err(Error::ConfigMissing {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(Error::ReadConfig {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn refuse_symlink(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(Error::ConfigIsSymbolicLink {
            path: path.to_path_buf(),
        }),
        Ok(_) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::ReadConfig {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn write_config(path: &Path, text: &str) -> Result<(), Error> {
    ensure_parent_exists(path)?;
    let permissions = existing_permissions(path)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (temp, file) = create_temp(path)?;

    let result = replace_file(path, &temp, file, text, permissions, parent);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn ensure_parent_exists(path: &Path) -> Result<(), Error> {
    let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Ok(());
    };

    if !parent.exists() {
        return Err(Error::ConfigDirectoryMissing {
            path: parent.to_path_buf(),
        });
    }

    Ok(())
}

fn existing_permissions(path: &Path) -> Result<Option<fs::Permissions>, Error> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata.permissions())),
        Ok(_) => Ok(None),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::ReadConfig {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// A candidate temporary path for `path`. It includes the process id and an
/// attempt number so concurrent updates do not share a file.
pub(super) fn temp_path(path: &Path, attempt: u32) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{}.{}.tmp", std::process::id(), attempt));
    path.with_file_name(name)
}

/// Creates a new temporary sibling without following an existing symlink or
/// sharing an existing file.
pub(super) fn create_temp(path: &Path) -> Result<(PathBuf, File), Error> {
    for attempt in 0..100 {
        let temp = temp_path(path, attempt);
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {}
            Err(source) => {
                return Err(Error::WriteConfig {
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    }

    Err(Error::WriteConfig {
        path: path.to_path_buf(),
        source: io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not create a unique temporary file",
        ),
    })
}

fn replace_file(
    path: &Path,
    temp: &Path,
    mut file: File,
    text: &str,
    permissions: Option<fs::Permissions>,
    parent: &Path,
) -> Result<(), Error> {
    let write_error = |source| Error::WriteConfig {
        path: path.to_path_buf(),
        source,
    };

    if let Some(permissions) = permissions {
        file.set_permissions(permissions).map_err(write_error)?;
    }
    file.write_all(text.as_bytes()).map_err(write_error)?;
    file.sync_all().map_err(write_error)?;
    drop(file);
    fs::rename(temp, path).map_err(write_error)?;

    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|source| Error::SyncConfigDirectory {
            path: path.to_path_buf(),
            directory: parent.to_path_buf(),
            source,
        })
}
