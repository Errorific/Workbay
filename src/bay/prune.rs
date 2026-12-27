use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::error::Error;
use crate::manifest::{self, Manifest};

use super::lifecycle::require_bay;
use super::{
    ARCHIVE_DIRECTORY, BayView, abbreviate_home, bay_name, bay_view, contains,
    without_archive_stamp_os,
};

/// An archived bay old enough for `bay prune` to remove.
#[derive(Debug)]
pub struct PrunableBay {
    /// The bay's directory below the archive.
    pub path: PathBuf,
    /// The name the bay had before it was archived.
    pub name: OsString,
    /// The manifest read from it.
    pub manifest: Manifest,
}

/// The archived bays a prune run would remove, and what it could not inspect.
#[derive(Debug)]
pub struct PrunePlan {
    /// The archive directory that was scanned.
    pub archive: PathBuf,
    /// The retention period in days the cutoff came from.
    pub days: u64,
    /// Archived bays archived before this instant are candidates.
    pub cutoff: Timestamp,
    /// The bays old enough to prune, in archive directory-name order.
    pub bays: Vec<PrunableBay>,
    /// What was left in place and why, as a clause each.
    pub warnings: Vec<String>,
}

impl PrunePlan {
    /// Removes the planned bays, or leaves them in place for a dry run.
    ///
    /// Bays are removed in plan order and the first failure aborts the run,
    /// naming what was removed before the failure and what could not be.
    pub fn execute(self, dry_run: bool) -> Result<Pruned, Error> {
        if !dry_run {
            remove_planned_bays(&self.bays)?;
        }

        Ok(Pruned {
            archive: self.archive,
            days: self.days,
            cutoff: self.cutoff,
            dry_run,
            bays: self.bays,
            warnings: self.warnings,
        })
    }
}

fn remove_planned_bays(bays: &[PrunableBay]) -> Result<(), Error> {
    let mut removed = Vec::new();
    for bay in bays {
        if let Err(source) = fs::remove_dir_all(&bay.path) {
            return Err(Error::RemoveArchivedBay {
                path: bay.path.clone(),
                removed: removed_message(&removed),
                source,
            });
        }
        removed.push(bay_name(&bay.path).to_string_lossy().into_owned());
    }
    Ok(())
}

fn removed_message(removed: &[String]) -> String {
    if removed.is_empty() {
        "none".to_owned()
    } else {
        removed.join(", ")
    }
}

/// The result of a prune run, real or dry.
#[derive(Debug)]
pub struct Pruned {
    /// The archive directory that was pruned.
    pub archive: PathBuf,
    /// The retention period in days the cutoff came from.
    pub days: u64,
    /// Archived bays archived before this instant were candidates.
    pub cutoff: Timestamp,
    /// Whether the run reported what it would remove without removing it.
    pub dry_run: bool,
    /// The bays the run removed, or would remove.
    pub bays: Vec<PrunableBay>,
    /// What was left in place and why, as a clause each.
    pub warnings: Vec<String>,
}

impl Pruned {
    /// Renders the prune result for a person, abbreviating paths below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        let archive = abbreviate_home(&self.archive, home.clone());
        let unit = if self.days == 1 { "day" } else { "days" };

        if self.bays.is_empty() {
            return format!(
                "No archived bays older than {} {unit} in {archive}",
                self.days
            );
        }

        let mut out = String::new();
        for bay in &self.bays {
            let action = if self.dry_run {
                "Would prune"
            } else {
                "✓ Pruned"
            };
            out.push_str(&format!(
                "{action} archived bay {} at {}\n",
                bay.name.to_string_lossy(),
                abbreviate_home(&bay.path, home.clone())
            ));
        }

        let count = self.bays.len();
        let noun = if count == 1 {
            "archived bay"
        } else {
            "archived bays"
        };
        let verb = if self.dry_run {
            "Would prune"
        } else {
            "Pruned"
        };
        out.push_str(&format!(
            "{verb} {count} {noun} older than {} {unit} from {archive}",
            self.days
        ));

        out
    }

    /// Renders the prune result as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            dry_run: bool,
            days: u64,
            cutoff: Timestamp,
            archive: String,
            bays: Vec<BayView>,
            warnings: &'a [String],
        }

        let bays = self
            .bays
            .iter()
            .map(|bay| bay_view(&bay.path, &bay.name, &bay.manifest))
            .collect();
        let view = View {
            dry_run: self.dry_run,
            days: self.days,
            cutoff: self.cutoff,
            archive: self.archive.to_string_lossy().into_owned(),
            bays,
            warnings: &self.warnings,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }
}

/// The cutoff before which archived bays are older than `days`.
///
/// The cutoff is calculated once from the UTC instant the run started, so
/// every entry is judged against the same moment. A span too large for a
/// timestamp puts the cutoff before any archive date, so nothing is pruned.
pub fn prune_cutoff(now: Timestamp, days: u64) -> Timestamp {
    let seconds = i128::from(days) * 86_400;
    let Ok(seconds) = i64::try_from(seconds) else {
        return Timestamp::MIN;
    };

    now.saturating_sub(SignedDuration::from_secs(seconds))
        .unwrap_or(Timestamp::MIN)
}

/// Plans which archived bays are old enough to prune.
///
/// Only real archived bays whose manifest records an `archived_at` before
/// `cutoff` are candidates. Entries that are not bays, whose manifest cannot
/// be read, or whose manifest records no archive date are left in place and
/// reported. `from` is the directory the command ran from, used to warn when
/// pruning removes the directory a shell holds.
pub fn plan_prune(
    root: &Path,
    cutoff: Timestamp,
    days: u64,
    from: Option<&Path>,
) -> Result<PrunePlan, Error> {
    let archive = root.join(ARCHIVE_DIRECTORY);
    let mut bays = Vec::new();
    let mut warnings = Vec::new();

    let entries = match fs::read_dir(&archive) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(PrunePlan {
                archive,
                days,
                cutoff,
                bays,
                warnings,
            });
        }
        Err(source) => {
            return Err(Error::ReadBay {
                path: archive,
                source,
            });
        }
    };

    for entry in entries {
        let entry = entry.map_err(|source| Error::ReadBay {
            path: archive.clone(),
            source,
        })?;
        let path = entry.path();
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

        if let Some(warning) = manifest::version_warning(&path, &manifest) {
            warnings.push(warning);
        }
        warnings.extend(manifest::content_warnings(&path, &manifest));

        let Some(archived_at) = manifest.archived_at else {
            warnings.push(format!(
                "{} is archived, but its manifest records no archive date",
                path.display()
            ));
            continue;
        };

        if archived_at < cutoff {
            let entry_name = bay_name(&path);
            bays.push(PrunableBay {
                path,
                name: without_archive_stamp_os(&entry_name),
                manifest,
            });
        }
    }

    bays.sort_by_key(|bay| bay_name(&bay.path));
    warnings.sort();

    if let Some(from) = from
        && let Some(bay) = bays.iter().find(|bay| contains(&bay.path, from))
    {
        warnings.push(format!(
            "the working directory is inside archived bay {} at {}; pruning removes the directory the shell holds",
            bay.name.to_string_lossy(),
            bay.path.display()
        ));
    }

    Ok(PrunePlan {
        archive,
        days,
        cutoff,
        bays,
        warnings,
    })
}
