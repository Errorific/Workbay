use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::Error;
use crate::manifest::{self, Manifest};

use super::lifecycle::require_bay;
use super::{
    ARCHIVE_DIRECTORY, BayView, DATE_COLUMN_WIDTH, SUMMARY_DISPLAY_WIDTH, abbreviate_home,
    bay_name, bay_view, contains, date_of, without_archive_stamp_os,
};

/// Which bays a listing covers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Location {
    /// Bays directly in the workbays root.
    Root,
    /// Bays in the archive.
    Archive,
}

/// The directory whose bays a listing covers.
fn bays_directory(root: &Path, location: Location) -> PathBuf {
    match location {
        Location::Root => root.to_path_buf(),
        Location::Archive => root.join(ARCHIVE_DIRECTORY),
    }
}

/// A bay found by `bay list`.
#[derive(Debug)]
pub struct Listed {
    /// The bay's directory.
    pub path: PathBuf,
    /// The manifest read from it.
    pub manifest: Manifest,
}

/// The bays `bay list` found, and what it could not report as a bay.
#[derive(Debug)]
pub struct Listing {
    /// Which bays were listed.
    pub location: Location,
    /// The workbays root the listing came from.
    pub root: PathBuf,
    /// The bays found, in directory-name order.
    pub bays: Vec<Listed>,
    /// What could not be listed as a bay, as a clause each.
    pub warnings: Vec<String>,
    /// The directory the command ran from, which marks the bay holding it.
    current: Option<PathBuf>,
}

impl Listing {
    /// The directory the bays were found in.
    fn directory(&self) -> PathBuf {
        bays_directory(&self.root, self.location)
    }

    /// The name the bay's live directory has or had.
    ///
    /// An archived bay reports the name it had before it was moved, which is
    /// its archive directory name without the date. A name without a date is
    /// used whole, as an entry moved into the archive by hand is.
    fn live_name(&self, bay: &Listed) -> OsString {
        let entry = bay_name(&bay.path);
        match self.location {
            Location::Root => entry,
            Location::Archive => without_archive_stamp_os(&entry),
        }
    }

    /// Whether `bay` holds the directory the command ran from.
    fn is_current(&self, bay: &Listed) -> bool {
        self.current
            .as_deref()
            .is_some_and(|from| contains(&bay.path, from))
    }

    /// The date a bay's row reports: when it was created, or archived.
    fn date(&self, bay: &Listed) -> String {
        match self.location {
            Location::Root => date_of(bay.manifest.created_at),
            Location::Archive => bay
                .manifest
                .archived_at
                .map(date_of)
                .unwrap_or_else(|| "-".to_owned()),
        }
    }

    /// Renders the listing for a person, abbreviating a path below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        let directory = abbreviate_home(&self.directory(), home);

        if self.bays.is_empty() {
            return match self.location {
                Location::Root => format!("No bays in {directory}"),
                Location::Archive => format!("No archived bays in {directory}"),
            };
        }

        let heading = match self.location {
            Location::Root => "Created",
            Location::Archive => "Archived",
        };
        let names: Vec<String> = self
            .bays
            .iter()
            .map(|bay| bay_name(&bay.path).to_string_lossy().into_owned())
            .collect();
        let width = names
            .iter()
            .map(|name| name.chars().count())
            .chain(std::iter::once("Name".len()))
            .max()
            .unwrap_or("Name".len());

        let mut out = format!(
            "  {:<width$}  {:<DATE_COLUMN_WIDTH$}  Summary\n",
            "Name", heading
        );
        for (bay, name) in self.bays.iter().zip(&names) {
            let marker = if self.is_current(bay) { "@" } else { " " };
            out.push_str(&format!(
                "{marker} {name:<width$}  {:<DATE_COLUMN_WIDTH$}  {}\n",
                self.date(bay),
                list_summary(&bay.manifest)
            ));
        }
        out.push('\n');

        let count = self.bays.len();
        let noun = match (self.location, count) {
            (Location::Root, 1) => "bay",
            (Location::Root, _) => "bays",
            (Location::Archive, 1) => "archived bay",
            (Location::Archive, _) => "archived bays",
        };
        out.push_str(&format!("{count} {noun} in {directory}"));

        out
    }

    /// Renders the listing as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View {
            bays: Vec<BayView>,
        }

        let bays = self
            .bays
            .iter()
            .map(|bay| bay_view(&bay.path, &self.live_name(bay), &bay.manifest))
            .collect();

        Ok(serde_json::to_string_pretty(&View { bays })?)
    }
}

/// The summary text `bay list` shows for a manifest.
pub(super) fn list_summary(manifest: &Manifest) -> String {
    let text = manifest::stored_summary(manifest)
        .and_then(first_display_line)
        .or_else(|| manifest::stored_description(manifest).and_then(first_display_line));

    match text {
        Some(text) => truncate_chars(&text, SUMMARY_DISPLAY_WIDTH),
        None => "-".to_owned(),
    }
}

fn first_display_line(value: &str) -> Option<String> {
    let line = value.split(manifest::is_line_break).next().unwrap_or("");
    let cleaned: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn truncate_chars(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        return value.to_owned();
    }
    let mut out: String = value.chars().take(width.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

/// Lists the bays in the workbays root or in its archive.
///
/// A bay is found the way every other command finds one: a real directory
/// holding a real manifest. An entry that does not qualify is reported as a
/// warning rather than failing the listing, so one stray directory cannot hide
/// the bays beside it.
///
/// `from` is the directory the command ran from, which marks the bay holding
/// it. Nothing is created or repaired: a missing root and a missing archive are
/// both empty listings.
pub fn list(root: &Path, location: Location, from: Option<&Path>) -> Result<Listing, Error> {
    let directory = bays_directory(root, location);

    let mut bays = Vec::new();
    let mut warnings = Vec::new();

    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        // No bays have been created yet, or none has been archived, so there
        // is nothing to list. Listing never creates the directory.
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(Listing {
                location,
                root: root.to_path_buf(),
                bays,
                warnings,
                current: from.map(Path::to_path_buf),
            });
        }
        Err(source) => {
            return Err(Error::ReadBay {
                path: directory,
                source,
            });
        }
    };

    for entry in entries {
        let entry = entry.map_err(|source| Error::ReadBay {
            path: directory.clone(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name();

        // Live discovery skips the archive by name. It is a deliberate
        // exception to what a bay is rather than an entry that failed to be one,
        // so it is skipped before anything reports on it. Other dot-directories
        // are discovered like any other, because a bay renamed by hand keeps its
        // name and a restored entry can carry a dot name.
        if location == Location::Root && name == ARCHIVE_DIRECTORY {
            continue;
        }

        // A failure to read one entry's type is reported rather than failing the
        // listing, because an entry can disappear between being listed and being
        // inspected, and the bays beside it are still worth reporting.
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(source) => {
                warnings.push(
                    Error::ReadBay {
                        path: path.clone(),
                        source,
                    }
                    .to_string(),
                );
                continue;
            }
        };
        if !(file_type.is_dir() || file_type.is_symlink()) {
            continue;
        }

        // The same rules every command targets a bay by, so a listing can only
        // contain something another command would act on.
        let path = match require_bay(path) {
            Ok(path) => path,
            Err(error) => {
                warnings.push(error.to_string());
                continue;
            }
        };

        let manifest = match manifest::read(&path) {
            Ok(manifest) => manifest,
            Err(error) => {
                warnings.push(error.to_string());
                continue;
            }
        };

        match (location, manifest.archived_at) {
            (Location::Root, Some(_)) => warnings.push(format!(
                "{} is live, but its manifest records it as archived; close it again to repair it",
                path.display()
            )),
            (Location::Archive, None) => warnings.push(format!(
                "{} is archived, but its manifest records no archive date",
                path.display()
            )),
            _ => {}
        }

        bays.push(Listed { path, manifest });
    }

    bays.sort_by_key(|bay| bay_name(&bay.path));
    warnings.sort();

    Ok(Listing {
        location,
        root: root.to_path_buf(),
        bays,
        warnings,
        current: from.map(Path::to_path_buf),
    })
}
