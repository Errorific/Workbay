//! Bays: their names, and finding, creating, and reporting them.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use petname::Petnames;
use serde::Serialize;

use crate::agent;
use crate::check;
use crate::error::Error;
use crate::manifest::{self, Manifest};

/// Longest bay name accepted, in characters.
pub const MAX_SLUG_LENGTH: usize = 64;

/// Number of words in a generated bay name.
const GENERATED_WORD_COUNT: u8 = 3;

/// Shortest word in a generated bay name, in characters.
const GENERATED_WORD_MIN_LENGTH: usize = 3;

/// Longest word in a generated bay name, in characters.
const GENERATED_WORD_MAX_LENGTH: usize = 7;

/// How many generated names may collide before creation gives up.
const MAX_GENERATED_ATTEMPTS: usize = 32;

/// Directory inside the workbays root that holds archived bays.
pub const ARCHIVE_DIRECTORY: &str = ".archive";

/// Width of the date column in `bay list`, for YYYY-MM-DD.
const DATE_COLUMN_WIDTH: usize = 10;

/// Maximum characters of summary shown by `bay list`.
const SUMMARY_DISPLAY_WIDTH: usize = 60;

/// A bay's name, valid as a single directory name.
///
/// Names are limited to lowercase letters, digits, and hyphens because they
/// become directory and archive names, and because a case-insensitive
/// filesystem would otherwise let two bays collide.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Slug(String);

impl Slug {
    /// Whether a value could be a name `bay` gives a bay.
    ///
    /// The grammar is stricter than what a filesystem allows, because a bay's
    /// name is also embedded in an archive name. It applies to names `bay`
    /// creates and to names given on the command line: a bay renamed by hand
    /// carries whatever name its directory has.
    fn is_valid(value: &str) -> bool {
        !value.is_empty()
            && value.chars().count() <= MAX_SLUG_LENGTH
            && value.chars().next().is_some_and(is_letter_or_digit)
            && value.chars().next_back().is_some_and(is_letter_or_digit)
            && value.chars().all(|c| is_letter_or_digit(c) || c == '-')
    }

    /// Validates a name given on the command line.
    pub fn parse(value: &str) -> Result<Self, Error> {
        if Self::is_valid(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(Error::InvalidSlug {
                slug: value.to_owned(),
            })
        }
    }

    /// The name as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of an archived bay's directory.
///
/// The name is the archive date and the name the bay carried before it was
/// moved, so a restore strips the date rather than reading the bay's name from
/// the manifest, which may be damaged or missing. It is not held to the slug
/// grammar, because `bay close` archives a bay renamed by hand under whatever
/// name its directory has.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveName(String);

impl ArchiveName {
    /// Validates the name of a directory in the archive.
    ///
    /// The name must be a single directory name, and so must the name the
    /// archive date leaves behind, so a value such as `../elsewhere` can never
    /// name a directory outside the root.
    pub fn parse(value: &str) -> Result<Self, Error> {
        if is_single_directory_name(value) && is_single_directory_name(without_archive_stamp(value))
        {
            Ok(Self(value.to_owned()))
        } else {
            Err(Error::InvalidArchiveName {
                name: value.to_owned(),
            })
        }
    }

    /// The name as it appears in the archive.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name the bay had before it was archived.
    ///
    /// An entry carrying no archive date uses its whole name, which is what a
    /// bay moved into the archive by hand has.
    pub fn live_name(&self) -> &str {
        without_archive_stamp(&self.0)
    }
}

/// The fields `bay create`, `bay status`, `bay close` and `bay restore`
/// report for a bay.
///
/// All of them describe a bay the same way, so they share one definition and a
/// change reaches every output together. `slug` is the bay's name, which is
/// the name of its directory. An archived bay listed by `bay list` reports the
/// name it had before it was moved instead, because its directory name carries
/// the archive date.
#[derive(Serialize)]
struct BayView {
    path: String,
    version: u32,
    slug: String,
    created_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archived_at: Option<Timestamp>,
}

/// Renders a bay's path, name and manifest as JSON.
fn to_json(path: &Path, name: &OsStr, manifest: &Manifest) -> Result<String, Error> {
    Ok(serde_json::to_string_pretty(&bay_view(
        path, name, manifest,
    ))?)
}

/// The fields every bay output reports.
fn bay_view(path: &Path, name: &OsStr, manifest: &Manifest) -> BayView {
    BayView {
        path: path.to_string_lossy().into_owned(),
        version: manifest.version,
        slug: name.to_string_lossy().into_owned(),
        created_at: manifest.created_at,
        summary: manifest::stored_summary(manifest).map(str::to_owned),
        description: manifest::stored_description(manifest).map(str::to_owned),
        archived_at: manifest.archived_at,
    }
}

/// A bay that was created.
#[derive(Debug)]
pub struct Created {
    /// The bay's directory.
    pub path: PathBuf,
    /// The bay's name, which is the name of its directory.
    pub name: OsString,
    /// The manifest written to it.
    pub manifest: Manifest,
}

impl Created {
    /// The created bay and where it is, as a clause.
    ///
    /// The success line and the warning that the shell did not move both name
    /// the bay this way, so someone reading either description, or only stderr,
    /// sees one account of which bay the command created and where it is.
    pub fn clause(&self, home: Option<OsString>) -> String {
        bay_at(&self.name, &self.path, home)
    }

    /// Renders the created bay for a person, abbreviating a path below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        format!("✓ Created {}", self.clause(home))
    }

    /// Renders the created bay as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        to_json(&self.path, &self.name, &self.manifest)
    }
}

/// A bay that a command is acting on, as reported by `bay status`.
///
/// The bay's identity and what its projects hold are read together, so a
/// command such as `bay close` gets both from one place and cannot act on a
/// different picture from the one `bay status` reports.
#[derive(Debug)]
pub struct Status {
    /// The bay's directory.
    pub path: PathBuf,
    /// The bay's name, which is the name of its directory.
    pub name: OsString,
    /// The manifest read from it.
    pub manifest: Manifest,
    /// The projects in it, each with what it holds that exists nowhere else.
    pub projects: Vec<check::Project>,
}

impl Status {
    /// Whether closing the bay would discard work.
    ///
    /// The answer comes from the bay's projects rather than from a separate
    /// test, so the report, the refusal and the forced discard all describe
    /// the same findings.
    pub fn is_safe_to_close(&self) -> bool {
        self.projects.iter().all(check::Project::is_clean)
    }

    /// What the bay's projects hold, as a clause for an error or a warning.
    pub fn findings(&self) -> String {
        self.projects
            .iter()
            .filter_map(|project| {
                project
                    .summary()
                    .map(|summary| format!("{} {summary}", project.name))
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// What is worth saying about a bay that is otherwise safe to close.
    ///
    /// A project whose only remote is the checkout it was copied from holds its
    /// work on this machine and nowhere else. Its checks pass when it is clean,
    /// so it is not a finding, but leaving it is worth a word. A project that
    /// also holds work of its own is already reported by what that work is, so
    /// this says nothing about it.
    pub fn warnings(&self) -> Vec<String> {
        self.projects
            .iter()
            .filter(|project| project.is_clean() && project.is_local_only())
            .map(|project| {
                format!(
                    "{} has no remote other than the checkout it was copied from, so its work is stored only on this machine",
                    project.name
                )
            })
            .collect()
    }

    /// The bay's status, derived from its projects.
    fn status(&self) -> check::Status {
        if self.is_safe_to_close() {
            check::Status::Clean
        } else {
            check::Status::Dirty
        }
    }

    /// Renders the bay for a person, abbreviating a path below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        let mut out = format!(
            "✓ Bay {} at {}, created {}",
            self.name.to_string_lossy(),
            abbreviate_home(&self.path, home),
            self.manifest.created_at
        );

        if let Some(archived_at) = self.manifest.archived_at {
            out.push_str(&format!(", archived {archived_at}"));
        }

        for project in &self.projects {
            for line in project.describe().lines() {
                out.push_str("\n  ");
                out.push_str(line);
            }
        }

        out
    }

    /// Renders the bay as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(flatten)]
            bay: BayView,
            status: check::Status,
            projects: &'a [check::Project],
        }

        let view = View {
            bay: bay_view(&self.path, &self.name, &self.manifest),
            status: self.status(),
            projects: &self.projects,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }
}

/// A bay's identity and manifest, as reported by the summary and description
/// commands.
#[derive(Debug)]
pub struct Details {
    /// The bay's directory.
    pub path: PathBuf,
    /// The bay's name, which is the name of its directory.
    pub name: OsString,
    /// The manifest read or written.
    pub manifest: Manifest,
}

impl Details {
    /// The stored summary, when set.
    pub fn summary(&self) -> Option<&str> {
        manifest::stored_summary(&self.manifest)
    }

    /// The stored description, when set.
    pub fn description(&self) -> Option<&str> {
        manifest::stored_description(&self.manifest)
    }

    /// Renders the bay as JSON using the shared bay shape.
    pub fn to_json(&self) -> Result<String, Error> {
        to_json(&self.path, &self.name, &self.manifest)
    }
}

/// Reads a bay's identity and manifest for the summary and description
/// commands.
pub fn details(bay: &Path) -> Result<Details, Error> {
    let path = require_bay(bay.to_path_buf())?;
    let name = bay_name(&path);
    let manifest = manifest::read(&path)?;

    Ok(Details {
        path,
        name,
        manifest,
    })
}

/// Which text field a command is reading or changing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TextField {
    Summary,
    Description,
}

impl TextField {
    fn validate(self, value: &str) -> Result<String, Error> {
        match self {
            Self::Summary => manifest::validate_summary(value),
            Self::Description => manifest::validate_description(value),
        }
    }
}

/// Sets a bay's summary.
pub fn set_summary(bay: &Path, value: &str) -> Result<Details, Error> {
    update_text(bay, TextField::Summary, Some(value))
}

/// Clears a bay's summary.
pub fn clear_summary(bay: &Path) -> Result<Details, Error> {
    update_text(bay, TextField::Summary, None)
}

/// Sets a bay's description.
pub fn set_description(bay: &Path, value: &str) -> Result<Details, Error> {
    update_text(bay, TextField::Description, Some(value))
}

/// Clears a bay's description.
pub fn clear_description(bay: &Path) -> Result<Details, Error> {
    update_text(bay, TextField::Description, None)
}

fn update_text(bay: &Path, field: TextField, value: Option<&str>) -> Result<Details, Error> {
    let value = value.map(|value| field.validate(value)).transpose()?;
    let path = require_bay(bay.to_path_buf())?;
    let name = bay_name(&path);
    let _lock = manifest::Lock::acquire(&path)?;
    let mut manifest = manifest::read(&path)?;

    match field {
        TextField::Summary => manifest.summary = value,
        TextField::Description => manifest.description = value,
    }
    manifest::write(&path, &manifest)?;

    Ok(Details {
        path,
        name,
        manifest,
    })
}

/// A bay that was archived by `bay close`.
#[derive(Debug)]
pub struct Archived {
    /// The bay's directory below the archive.
    pub path: PathBuf,
    /// The bay's name, which is the name of its live directory.
    pub name: OsString,
    /// The manifest written to it.
    pub manifest: Manifest,
    /// What was archived without being stored anywhere else, when close was
    /// forced past it.
    pub discarded: Option<String>,
    /// What the close warned about, as a clause per project.
    pub warnings: Vec<String>,
}

impl Archived {
    /// Renders the archived bay for a person, abbreviating a path below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        format!(
            "✓ Archived bay {} to {}",
            self.name.to_string_lossy(),
            abbreviate_home(&self.path, home)
        )
    }

    /// The bay as a clause, for a warning that names what the command did.
    pub fn clause(&self, home: Option<OsString>) -> String {
        bay_at(&self.name, &self.path, home)
    }

    /// Renders the archived bay as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            #[serde(flatten)]
            bay: BayView,
            discarded: &'a Option<String>,
            warnings: &'a [String],
        }

        let view = View {
            bay: bay_view(&self.path, &self.name, &self.manifest),
            discarded: &self.discarded,
            warnings: &self.warnings,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }
}

/// A bay that was restored out of the archive.
#[derive(Debug)]
pub struct Restored {
    /// The bay's directory in the workbays root.
    pub path: PathBuf,
    /// The bay's name, which is the name of its directory.
    pub name: OsString,
    /// The manifest written to it.
    pub manifest: Manifest,
}

impl Restored {
    /// The restored bay and where it is, as a clause.
    ///
    /// The success line and the warning that the shell did not move both name
    /// the bay this way, so someone reading either description, or only stderr,
    /// sees one account of which bay the command restored and where it is.
    pub fn clause(&self, home: Option<OsString>) -> String {
        format!(
            "bay {} to {}",
            self.name.to_string_lossy(),
            abbreviate_home(&self.path, home)
        )
    }

    /// Renders the restored bay for a person, abbreviating a path below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        format!("✓ Restored {}", self.clause(home))
    }

    /// Renders the restored bay as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        to_json(&self.path, &self.name, &self.manifest)
    }
}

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
fn list_summary(manifest: &Manifest) -> String {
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
            let mut removed = Vec::new();
            for bay in &self.bays {
                if let Err(source) = fs::remove_dir_all(&bay.path) {
                    return Err(Error::RemoveArchivedBay {
                        path: bay.path.clone(),
                        removed: if removed.is_empty() {
                            "none".to_owned()
                        } else {
                            removed.join(", ")
                        },
                        source,
                    });
                }
                removed.push(bay_name(&bay.path).to_string_lossy().into_owned());
            }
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

/// Creates the bay's directory, its agent instructions, and its manifest.
///
/// The directory is created exclusively, so an existing path of any kind is an
/// error rather than something to write into. The manifest is written last, so
/// a failure or a crash before it leaves a directory that bay does not treat as
/// a bay. If writing any of the contents fails the directory is removed again,
/// so a failed attempt does not block the next one.
pub fn create(
    root: &Path,
    slug: &Slug,
    summary: Option<&str>,
    description: Option<&str>,
) -> Result<Created, Error> {
    create_with(root, slug, summary, description, |bay, manifest| {
        agent::write_instructions(bay)?;
        let _lock = manifest::Lock::acquire(bay)?;
        manifest::write(bay, manifest)
    })
}

/// Creates a bay with a name generated from three random words.
///
/// A generated name that collides with an existing path is replaced with
/// another, so the created bay is unique among the live entries in the
/// workbays root.
pub fn create_generated(
    root: &Path,
    summary: Option<&str>,
    description: Option<&str>,
) -> Result<Created, Error> {
    let petnames = generated_petnames()?;
    let mut rng = rand::rng();
    let namer = petnames.namer(GENERATED_WORD_COUNT, "-");
    let mut names = namer.iter(&mut rng);

    create_generated_with(root, summary, description, || {
        let name = names.next().ok_or(Error::GeneratedSlugUnavailable)?;
        generated_slug(&name)
    })
}

fn create_generated_with(
    root: &Path,
    summary: Option<&str>,
    description: Option<&str>,
    mut next_slug: impl FnMut() -> Result<Slug, Error>,
) -> Result<Created, Error> {
    for _ in 0..MAX_GENERATED_ATTEMPTS {
        let slug = next_slug()?;
        match create(root, &slug, summary, description) {
            Ok(created) => return Ok(created),
            Err(Error::BayExists { .. }) => continue,
            Err(error) => return Err(error),
        }
    }

    Err(Error::SlugGenerationExhausted {
        attempts: MAX_GENERATED_ATTEMPTS,
    })
}

/// Validates a generated name and turns it into a slug.
fn generated_slug(name: &str) -> Result<Slug, Error> {
    let words: Vec<&str> = name.split('-').collect();
    let distinct = words
        .iter()
        .enumerate()
        .all(|(index, word)| !words[..index].contains(word));

    if words.len() != GENERATED_WORD_COUNT as usize
        || words.iter().any(|word| !is_generated_word(word))
        || !distinct
    {
        return Err(Error::InvalidGeneratedSlug {
            name: name.to_owned(),
        });
    }

    Slug::parse(name).map_err(|_| Error::InvalidGeneratedSlug {
        name: name.to_owned(),
    })
}

/// Whether a word from a generated bay name has the shape bay generates.
fn is_generated_word(word: &str) -> bool {
    (GENERATED_WORD_MIN_LENGTH..=GENERATED_WORD_MAX_LENGTH).contains(&word.len())
        && word.bytes().all(|byte| byte.is_ascii_lowercase())
}

/// The word lists a generated bay name draws from.
fn generated_petnames() -> Result<Petnames<'static>, Error> {
    let mut petnames = Petnames::small();
    petnames.retain(is_generated_word);
    require_usable_generated_words(&petnames)?;
    Ok(petnames)
}

/// Refuses word lists that cannot supply a word for every generated position.
fn require_usable_generated_words(petnames: &Petnames<'_>) -> Result<(), Error> {
    let empty = [&petnames.adverbs, &petnames.adjectives, &petnames.nouns]
        .into_iter()
        .any(|list| list.is_empty());
    if empty {
        Err(Error::GeneratedSlugUnavailable)
    } else {
        Ok(())
    }
}

fn create_with(
    root: &Path,
    slug: &Slug,
    summary: Option<&str>,
    description: Option<&str>,
    write_contents: impl FnOnce(&Path, &Manifest) -> Result<(), Error>,
) -> Result<Created, Error> {
    let summary = summary.map(manifest::validate_summary).transpose()?;
    let description = description
        .map(manifest::validate_description)
        .transpose()?;

    // Read the clock before creating anything, so a broken system clock cannot
    // leave a directory without a manifest behind.
    let mut manifest = Manifest::new(now_to_the_second());
    manifest.summary = summary;
    manifest.description = description;

    fs::create_dir_all(root).map_err(|source| Error::CreateWorkbaysRoot {
        path: root.to_path_buf(),
        source,
    })?;

    let path = root.join(slug.as_str());
    fs::create_dir(&path).map_err(|source| match source.kind() {
        io::ErrorKind::AlreadyExists => Error::BayExists { path: path.clone() },
        _ => Error::CreateBay {
            path: path.clone(),
            source,
        },
    })?;

    if let Err(error) = write_contents(&path, &manifest) {
        // The directory was created exclusively for this bay moments ago, so
        // everything in it was written by this attempt. Removing it leaves no
        // half-bay that would block a retry.
        let _ = fs::remove_dir_all(&path);
        return Err(error);
    }

    Ok(Created {
        path,
        name: OsString::from(slug.as_str()),
        manifest,
    })
}

/// Finds the bay that `slug` names in `root`.
pub fn find_named(root: &Path, slug: &Slug) -> Result<PathBuf, Error> {
    let path = root.join(slug.as_str());
    require_root(root, &path)?;

    require_bay(path)
}

/// Confirms that the workbays root is a directory.
///
/// `path` is what the command was looking for below the root, so a root that is
/// missing or is not a directory is reported against the root rather than as an
/// entry that is not there.
fn require_root(root: &Path, path: &Path) -> Result<(), Error> {
    let not_a_root = || Error::WorkbaysRootNotDirectory {
        path: path.to_path_buf(),
        root: root.to_path_buf(),
    };

    match fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(not_a_root()),
        // A root that cannot be reached because a path above it is a file is
        // as absent as one that is not there at all, and the fix is the same.
        Err(source)
            if matches!(
                source.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Err(not_a_root())
        }
        Err(source) => Err(Error::ReadBay {
            path: root.to_path_buf(),
            source,
        }),
    }
}

/// Finds the bay that contains `from`, a directory below `root`.
///
/// The bay is the topmost directory below the root on the way to `from`, so a
/// working directory inside a project inside a bay still names the bay. Only a
/// directory directly below the root can be a bay: the root itself holds no
/// bay, nothing outside the root does either, and the archive holds archived
/// bays rather than live ones.
pub fn find_containing(root: &Path, from: &Path) -> Result<PathBuf, Error> {
    // The working directory arrives from the operating system with symlinks
    // already resolved, while the root is the configured path as written.
    // Resolving both finds a bay below a root that is itself a symbolic link.
    // Falling back to the path as written covers a root that does not exist,
    // where nothing below it can be a bay either way.
    let resolved_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let resolved_from = from.canonicalize().unwrap_or_else(|_| from.to_path_buf());

    let name = resolved_from
        .strip_prefix(&resolved_root)
        .ok()
        .and_then(|rest| rest.components().next())
        .and_then(|component| match component {
            Component::Normal(name) => Some(name),
            _ => None,
        });

    let Some(name) = name else {
        return Err(Error::NotInsideBay {
            from: from.to_path_buf(),
            root: root.to_path_buf(),
        });
    };

    if name == ARCHIVE_DIRECTORY {
        return Err(Error::ArchiveIsNotABay {
            path: root.join(name),
        });
    }

    // Joining the name onto the configured root rather than the resolved one
    // reports the bay at the path the user configured.
    require_bay(root.join(name))
}

/// Reports a bay's identity and what its projects hold.
///
/// The bay's directory is confirmed to hold a manifest first, so a command
/// pointed at the wrong path reports a missing bay rather than an unreadable
/// manifest. What the projects hold is then read from the disk, which is what
/// `bay close` refuses on.
pub fn status(bay: &Path) -> Result<Status, Error> {
    let path = require_bay(bay.to_path_buf())?;
    let name = bay_name(&path);
    let manifest = manifest::read(&path)?;
    let projects = check::bay(&path)?;

    Ok(Status {
        path,
        name,
        manifest,
        projects,
    })
}

/// Archives a bay, refusing to unless its contents are safe to discard.
///
/// The decision comes from [`Status::is_safe_to_close`], so a bay is never
/// archived on the strength of a check that did not run. The bay is renamed
/// into the archive rather than deleted, so a wrong decision costs a restore
/// rather than the work.
pub fn close(root: &Path, bay: &Path, force: bool) -> Result<Archived, Error> {
    close_at(root, bay, force, now_to_the_second())
}

/// Archives a bay, recording `archived_at` as the time it happened.
fn close_at(
    root: &Path,
    bay: &Path,
    force: bool,
    archived_at: Timestamp,
) -> Result<Archived, Error> {
    let status = status(bay)?;
    close_from_status(root, status, force, archived_at)
}

/// Archives a bay after its status check has been taken.
///
/// The manifest is read again under the lock, so updates made after the status
/// check are kept.
fn close_from_status(
    root: &Path,
    status: Status,
    force: bool,
    archived_at: Timestamp,
) -> Result<Archived, Error> {
    // A forced close archives what a plain close would have refused, and says
    // what that was once the bay is safely in the archive.
    let discarded = if status.is_safe_to_close() {
        None
    } else {
        Some(status.findings())
    };

    if !force && let Some(findings) = &discarded {
        return Err(Error::BayNotSafeToClose {
            path: status.path.clone(),
            findings: findings.clone(),
        });
    }

    let warnings = status.warnings();

    let Status {
        path: live, name, ..
    } = status;

    // The manifest and the directory name record the same moment, so
    // restoring an archive never has to choose between them.
    let archive_directory = root.join(ARCHIVE_DIRECTORY);
    let mut archive_name = OsString::from(format!("{}-", archive_stamp(archived_at)));
    // The archive date is the only part of the name bay chooses. The rest is
    // the live directory's name, so nothing inside the bay can redirect it.
    archive_name.push(&name);
    let path = archive_directory.join(archive_name);

    fs::create_dir_all(&archive_directory).map_err(|source| Error::CreateArchive {
        path: archive_directory,
        source,
    })?;

    // Renaming onto an empty directory replaces it without complaint, so the
    // destination is checked rather than left for the rename to reject. A
    // destination created in between costs an empty directory, not a bay.
    match fs::symlink_metadata(&path) {
        Ok(_) => return Err(Error::ArchiveOccupied { path }),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(Error::ReadArchiveDestination { path, source });
        }
    }

    // The manifest is re-read under the lock so a description update that
    // landed after the status check is kept. The lock is held through the
    // rename, so no writer can target the old path after the bay moves.
    let _lock = manifest::Lock::acquire(&live)?;
    let mut manifest = manifest::read(&live)?;

    // Record the archive date before moving the bay. A failure after this
    // leaves a live bay whose manifest says it was archived, which a repeated
    // close repairs. The other order would leave an archived bay with no
    // archive date and nothing to fill it in.
    manifest.archived_at = Some(archived_at);
    manifest::write(&live, &manifest)?;

    fs::rename(&live, &path).map_err(|source| Error::ArchiveBay {
        from: live,
        to: path.clone(),
        source,
    })?;

    Ok(Archived {
        path,
        name,
        manifest,
        discarded,
        warnings,
    })
}

/// The directory an archived bay occupies inside the archive.
///
/// A command that moves a bay needs this before the restore, because the
/// rename takes the entry away: a shell standing in it is left somewhere that
/// no longer exists.
pub(crate) fn archived_path(root: &Path, name: &ArchiveName) -> PathBuf {
    root.join(ARCHIVE_DIRECTORY).join(name.as_str())
}

/// Confirms that nothing already occupies the destination of a restore.
fn require_restore_destination_available(to: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(to) {
        Ok(_) => Err(Error::RestoreOccupied {
            path: to.to_path_buf(),
        }),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::ReadRestoreDestination {
            path: to.to_path_buf(),
            source,
        }),
    }
}

/// Moves an archived bay back into the workbays root.
///
/// The bay returns under the name it had before it was archived, which is the
/// archive entry's name without the archive date. A name already taken in the
/// root is an error rather than something to restore over, because the bay
/// would land on top of another.
pub fn restore(root: &Path, name: &ArchiveName) -> Result<Restored, Error> {
    let from = archived_path(root, name);
    require_root(root, &from)?;
    let from = require_bay(from)?;
    let live_name = name.live_name();
    let to = root.join(live_name);

    // Check before locking so a refused restore does not create a lock file in
    // the archive, then check again under the lock for a concurrent restore.
    require_restore_destination_available(&to)?;
    let _lock = manifest::Lock::acquire(&from)?;
    let mut manifest = manifest::read(&from)?;
    require_restore_destination_available(&to)?;

    // A live bay records no archive date, so the manifest is made live before
    // the move. A failure after this leaves the bay in the archive without the
    // date, which a repeated restore repairs; the other order would leave a
    // live bay whose manifest still reads as archived.
    manifest.archived_at = None;
    manifest::write(&from, &manifest)?;

    fs::rename(&from, &to).map_err(|source| Error::RestoreBay {
        from,
        to: to.clone(),
        source,
    })?;

    Ok(Restored {
        path: to,
        name: OsString::from(live_name),
        manifest,
    })
}

/// Whether a directory is the bay itself or sits inside it.
///
/// The working directory arrives from the operating system with symbolic links
/// resolved, while a bay is named at the path the user configured, so both are
/// resolved before they are compared.
pub fn contains(bay: &Path, directory: &Path) -> bool {
    let bay = bay.canonicalize().unwrap_or_else(|_| bay.to_path_buf());
    let directory = directory
        .canonicalize()
        .unwrap_or_else(|_| directory.to_path_buf());

    directory.starts_with(&bay)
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

/// Confirms that a directory is a bay and returns its path.
///
/// A bay is a real directory in the root holding a manifest that is a real
/// file. Symbolic links are refused rather than followed: a bay is archived by
/// renaming it, so archiving a link would move the link and leave the bay's
/// contents where they are.
fn require_bay(path: PathBuf) -> Result<PathBuf, Error> {
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(Error::BayIsSymbolicLink { path });
        }
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(Error::BayNotFound { path }),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Err(Error::BayNotFound { path });
        }
        Err(source) => return Err(Error::ReadBay { path, source }),
    }

    let manifest = path.join(manifest::FILE_NAME);
    match fs::symlink_metadata(&manifest) {
        Ok(metadata) if metadata.is_file() => Ok(path),
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(Error::ManifestIsSymbolicLink { path: manifest })
        }
        Ok(_) => Err(Error::ManifestNotAFile { path: manifest }),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Err(Error::NotABay { path }),
        Err(source) => Err(Error::ReadManifest {
            path: manifest,
            source,
        }),
    }
}

/// The name a bay carries, which is the name of its directory.
///
/// A bay is created at `<root>/<slug>` and archived under a name built from its
/// archive date and this name, so a command reads the name from the live
/// directory rather than from the archive.
fn bay_name(path: &Path) -> OsString {
    // Every bay path is the workbays root joined with a directory name, so a
    // bay always has one, whether it was named on the command line or found
    // from the working directory.
    path.file_name()
        .expect("a bay is a directory below the workbays root")
        .to_os_string()
}

/// A lowercase ASCII letter or a digit, the only characters a slug may
/// start or end with.
fn is_letter_or_digit(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit()
}

/// Whether a value names one directory rather than a path.
fn is_single_directory_name(value: &str) -> bool {
    let mut components = Path::new(value).components();

    // Comparing the component with the whole value rejects a trailing
    // separator or a trailing `.`, which the components normalise away.
    match components.next() {
        Some(Component::Normal(name)) => name == OsStr::new(value) && components.next().is_none(),
        _ => false,
    }
}

/// The name with an archive date removed from the front, if it carries one.
fn without_archive_stamp(name: &str) -> &str {
    match name.split_once('-') {
        Some((stamp, bay)) if is_archive_stamp(stamp) => bay,
        _ => name,
    }
}

/// The name of an archived directory with its archive date removed.
///
/// A name that is not valid UTF-8 cannot carry a stamp this binary wrote, so it
/// is used whole, as a name without a stamp is.
fn without_archive_stamp_os(name: &OsStr) -> OsString {
    name.to_str().map_or_else(
        || name.to_os_string(),
        |name| without_archive_stamp(name).into(),
    )
}

/// Whether a value has the shape [`archive_stamp`] writes.
fn is_archive_stamp(value: &str) -> bool {
    let bytes = value.as_bytes();

    bytes.len() == 16
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'T'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'Z'
}

/// The UTC date of a timestamp, as `YYYY-MM-DD`.
fn date_of(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .date()
        .to_string()
}

/// The current time, truncated to the second.
fn now_to_the_second() -> Timestamp {
    let now = Timestamp::now();
    Timestamp::from_second(now.as_second()).expect("the seconds of a valid timestamp are in range")
}

/// The archive date as it appears in an archived bay's directory name.
///
/// Lexical order is chronological and the stamp carries no punctuation, so it
/// sorts, needs no quoting, and cannot collide with another archive of the
/// same bay at a different second.
fn archive_stamp(at: Timestamp) -> String {
    let datetime = at.to_zoned_datetime(TimeZone::UTC).datetime();
    let (date, time) = (datetime.date(), datetime.time());

    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        date.year(),
        date.month(),
        date.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

/// A bay named by its directory, as the clause a warning leads with.
///
/// `bay create` and `bay close` both warn about a shell they could not move, so
/// both name the bay the same way and the two warnings stay interchangeable.
fn bay_at(name: &OsStr, path: &Path, home: Option<OsString>) -> String {
    format!(
        "bay {} at {}",
        name.to_string_lossy(),
        abbreviate_home(path, home)
    )
}

/// Renders a path with a leading home directory replaced by `~`.
pub(crate) fn abbreviate_home(path: &Path, home: Option<OsString>) -> String {
    let Some(home) = home.map(PathBuf::from).filter(|home| home.is_absolute()) else {
        return path.display().to_string();
    };

    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn slug(value: &str) -> Slug {
        Slug::parse(value).expect("valid slug")
    }

    fn manifest() -> Manifest {
        Manifest::new("2026-11-16T05:12:34Z".parse().expect("timestamp"))
    }

    fn archived_manifest() -> Manifest {
        let mut manifest = manifest();
        manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
        manifest
    }

    /// Creates a directory holding a manifest, so that it is a bay.
    fn write_bay(path: &Path) {
        fs::create_dir_all(path).expect("creates the bay directory");
        manifest::write(path, &manifest()).expect("writes the manifest");
    }

    /// Creates an archived bay in `root` under `name`.
    fn write_archived(root: &Path, name: &str) -> PathBuf {
        let path = root.join(ARCHIVE_DIRECTORY).join(name);
        fs::create_dir_all(&path).expect("creates the archive entry");
        manifest::write(&path, &archived_manifest()).expect("writes the manifest");
        path
    }

    fn archive_name(value: &str) -> ArchiveName {
        ArchiveName::parse(value).expect("valid archive name")
    }

    #[test]
    fn accepts_lowercase_names() {
        for value in ["a", "fix-retry", "task-42", "9-lives"] {
            assert_eq!(Slug::parse(value).expect("valid").as_str(), value);
        }
    }

    #[test]
    fn accepts_a_name_at_the_length_limit() {
        let value = "a".repeat(MAX_SLUG_LENGTH);

        assert_eq!(Slug::parse(&value).expect("valid").as_str(), value.as_str());
    }

    #[test]
    fn rejects_names_that_are_not_safe_directory_names() {
        let too_long = "a".repeat(MAX_SLUG_LENGTH + 1);
        for value in [
            "",
            "Fix-Retry",
            "fix_retry",
            "-fix",
            "fix-",
            "fix--retry-",
            "fix retry",
            "../escape",
            "/absolute",
            ".hidden",
            "café",
            "fix.retry",
        ] {
            assert!(
                matches!(Slug::parse(value), Err(Error::InvalidSlug { slug }) if slug == value),
                "accepted {value:?}"
            );
        }
        assert!(Slug::parse(&too_long).is_err(), "accepted the length limit");
    }

    #[test]
    fn creates_the_root_the_bay_and_its_manifest() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let created = create(&root, &slug("fix-retry"), None, None).expect("creates");

        assert_eq!(created.path, root.join("fix-retry"));
        assert!(created.path.is_dir());
        let text = fs::read_to_string(created.path.join(manifest::FILE_NAME)).expect("reads");
        let read: Manifest = serde_json::from_str(&text).expect("parses");
        assert_eq!(read.version, manifest::VERSION);
        assert_eq!(created.name, OsString::from("fix-retry"));
        assert!(read.archived_at.is_none());
        assert_eq!(
            fs::read_to_string(created.path.join(agent::INSTRUCTIONS_FILE_NAME))
                .expect("reads the instructions"),
            agent::instructions()
        );
    }

    #[test]
    fn refuses_an_existing_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let existing = root.join("fix-retry");
        fs::create_dir_all(&existing).expect("creates directory");
        fs::write(existing.join("notes.md"), "work in progress").expect("writes file");

        let error = create(&root, &slug("fix-retry"), None, None).expect_err("refuses");

        assert!(matches!(error, Error::BayExists { path } if path == existing));
        assert_eq!(
            fs::read_to_string(existing.join("notes.md")).expect("reads"),
            "work in progress"
        );
        assert!(!existing.join(manifest::FILE_NAME).exists());
    }

    #[test]
    fn refuses_an_existing_file_at_the_bay_path() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates root");
        fs::write(root.join("fix-retry"), "not a bay").expect("writes file");

        let error = create(&root, &slug("fix-retry"), None, None).expect_err("refuses");

        assert!(matches!(error, Error::BayExists { .. }));
    }

    #[test]
    fn creates_a_bay_with_a_generated_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let created = create_generated(&root, None, None).expect("creates");

        let name = created.name.to_str().expect("the name is UTF-8");
        assert!(Slug::parse(name).is_ok());
        assert_eq!(created.path, root.join(name));
        assert!(created.path.join(manifest::FILE_NAME).is_file());
        assert_eq!(
            fs::read_to_string(created.path.join(agent::INSTRUCTIONS_FILE_NAME))
                .expect("reads the instructions"),
            agent::instructions()
        );
    }

    #[test]
    fn refuses_a_generated_name_that_does_not_have_the_expected_shape() {
        assert_eq!(
            generated_slug("oddly-calm-dog").expect("accepts").as_str(),
            "oddly-calm-dog"
        );

        for value in [
            "bad-name",
            "oddly-calm",
            "oddly-calm-dog-extra",
            "Oddly-calm-dog",
            "oddly-calm-42",
            "a-calm-dog",
            "oddly-calm-calm",
        ] {
            let error = generated_slug(value).expect_err("refuses");
            let matches_name = matches!(
                &error,
                Error::InvalidGeneratedSlug { name } if name.as_str() == value
            );
            assert!(matches_name, "unexpected error for {value:?}: {error}");
        }
    }

    #[test]
    fn refuses_to_generate_when_a_word_list_has_no_usable_words() {
        for petnames in [
            Petnames::new("", "", ""),
            Petnames::new("oddly", "", "dog"),
            Petnames::new("oddly", "calm", ""),
        ] {
            let error = require_usable_generated_words(&petnames).expect_err("refuses");
            assert!(matches!(error, Error::GeneratedSlugUnavailable));
        }
    }

    #[test]
    fn generated_word_lists_hold_short_distinct_words() {
        let petnames = generated_petnames().expect("generates");
        let mut words = Vec::new();

        for list in [&petnames.adverbs, &petnames.adjectives, &petnames.nouns] {
            assert!(!list.is_empty());
            for word in list.iter() {
                assert!(
                    is_generated_word(word),
                    "unexpected generated word {word:?}"
                );
                words.push(*word);
            }
        }

        let total = words.len();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), total, "a word appears in more than one list");
    }

    #[test]
    fn generated_names_are_three_distinct_short_words() {
        let petnames = generated_petnames().expect("generates");
        let mut rng = rand::rng();
        let longest = GENERATED_WORD_COUNT as usize * GENERATED_WORD_MAX_LENGTH
            + (GENERATED_WORD_COUNT as usize - 1);

        for name in petnames
            .namer(GENERATED_WORD_COUNT, "-")
            .iter(&mut rng)
            .take(200)
        {
            let slug = Slug::parse(&name).expect("generated name is a valid slug");
            let words: Vec<&str> = slug.as_str().split('-').collect();
            assert_eq!(words.len(), GENERATED_WORD_COUNT as usize);

            let mut distinct = words.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), words.len(), "repeated word in {name}");

            for word in words {
                assert!(is_generated_word(word), "unexpected word in {name}");
            }
            assert!(name.len() <= longest, "generated name is too long: {name}");
        }
    }

    #[test]
    fn retries_a_generated_name_that_already_exists() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let existing = root.join("oddly-calm-dog");
        fs::create_dir_all(&existing).expect("creates directory");
        fs::write(existing.join("notes.md"), "work in progress").expect("writes file");
        let mut candidates = [slug("oddly-calm-dog"), slug("luckily-able-ant")].into_iter();

        let created = create_generated_with(&root, None, None, || {
            Ok(candidates.next().expect("a candidate"))
        })
        .expect("creates");

        assert_eq!(created.name, OsString::from("luckily-able-ant"));
        assert_eq!(
            fs::read_to_string(existing.join("notes.md")).expect("reads"),
            "work in progress"
        );
    }

    #[test]
    fn retries_a_generated_name_that_is_an_existing_file() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let existing = root.join("oddly-calm-dog");
        fs::create_dir_all(&root).expect("creates root");
        fs::write(&existing, "not a bay").expect("writes file");
        let mut candidates = [slug("oddly-calm-dog"), slug("luckily-able-ant")].into_iter();

        let created = create_generated_with(&root, None, None, || {
            Ok(candidates.next().expect("a candidate"))
        })
        .expect("creates");

        assert_eq!(created.name, OsString::from("luckily-able-ant"));
        assert_eq!(fs::read_to_string(&existing).expect("reads"), "not a bay");
    }

    #[test]
    fn reports_when_generated_names_are_all_taken() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let existing = root.join("fix-retry");
        fs::create_dir_all(&existing).expect("creates directory");
        fs::write(existing.join("notes.md"), "work in progress").expect("writes file");

        let error =
            create_generated_with(&root, None, None, || Ok(slug("fix-retry"))).expect_err("fails");

        assert!(matches!(
            error,
            Error::SlugGenerationExhausted { attempts } if attempts == MAX_GENERATED_ATTEMPTS
        ));
        assert_eq!(
            fs::read_to_string(existing.join("notes.md")).expect("reads"),
            "work in progress"
        );
        assert!(!existing.join(manifest::FILE_NAME).exists());
        let entries: Vec<_> = fs::read_dir(&root)
            .expect("reads root")
            .map(|entry| entry.expect("reads entry").file_name())
            .collect();
        assert_eq!(entries, vec![OsString::from("fix-retry")]);
    }

    #[test]
    fn reports_a_root_that_cannot_be_created() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::write(&root, "not a directory").expect("writes file");

        let error = create(&root, &slug("fix-retry"), None, None).expect_err("fails");

        assert!(matches!(error, Error::CreateWorkbaysRoot { path, .. } if path == root));
    }

    #[test]
    fn describes_the_created_bay_with_an_absolute_path() {
        let directory = TempDir::new().expect("temp dir");
        let created = create(directory.path(), &slug("fix-retry"), None, None).expect("creates");

        assert_eq!(
            created.describe(Some(OsString::from("/home/woba"))),
            format!("✓ Created bay fix-retry at {}", created.path.display())
        );
    }

    #[test]
    fn describes_the_created_bay_with_an_abbreviated_path() {
        let created = Created {
            path: PathBuf::from("/home/woba/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: manifest(),
        };

        assert_eq!(
            created.describe(Some(OsString::from("/home/woba"))),
            "✓ Created bay fix-retry at ~/workbays/fix-retry"
        );
    }

    #[test]
    fn removes_the_directory_when_the_manifest_cannot_be_written() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let error = create_with(&root, &slug("fix-retry"), None, None, |bay, _| {
            // Leave a manifest behind, as a failed directory sync after a
            // successful rename would.
            fs::write(bay.join(manifest::FILE_NAME), "{}").expect("writes a manifest");
            Err(Error::WriteManifest {
                path: bay.join(manifest::FILE_NAME),
                source: io::Error::other("disk full"),
            })
        })
        .expect_err("fails");

        assert!(matches!(error, Error::WriteManifest { .. }));
        assert!(
            !root.join("fix-retry").exists(),
            "a failed attempt left a bay behind"
        );
    }

    #[test]
    fn removes_the_directory_when_the_instructions_cannot_be_written() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let error = create_with(&root, &slug("fix-retry"), None, None, |bay, _| {
            Err(Error::WriteAgentInstructions {
                path: bay.join(agent::INSTRUCTIONS_FILE_NAME),
                source: io::Error::other("disk full"),
            })
        })
        .expect_err("fails");

        assert!(matches!(error, Error::WriteAgentInstructions { .. }));
        assert!(
            !root.join("fix-retry").exists(),
            "a failed attempt left a bay behind"
        );
    }

    #[test]
    fn json_names_the_bay_and_its_manifest_fields() {
        let directory = TempDir::new().expect("temp dir");
        let created = create(directory.path(), &slug("fix-retry"), None, None).expect("creates");

        let value: serde_json::Value =
            serde_json::from_str(&created.to_json().expect("renders")).expect("parses");

        assert_eq!(value["path"], serde_json::json!(created.path));
        assert_eq!(value["version"], serde_json::json!(manifest::VERSION));
        assert_eq!(value["slug"], serde_json::json!("fix-retry"));
        assert!(value["created_at"].is_string());
    }

    #[test]
    fn finds_a_bay_by_slug() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        write_bay(&bay);

        assert_eq!(
            find_named(directory.path(), &slug("fix-retry")).expect("finds"),
            bay
        );
    }

    #[test]
    fn find_named_reports_a_bay_that_is_not_there() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates the root");

        let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

        assert!(matches!(error, Error::BayNotFound { path } if path == root.join("fix-retry")));
    }

    #[test]
    fn find_named_names_the_root_when_it_is_missing() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

        assert!(
            matches!(error, Error::WorkbaysRootNotDirectory { path, root: reported }
                if path == root.join("fix-retry") && reported == root),
            "a missing root was reported as a missing bay"
        );
    }

    #[test]
    fn find_named_reports_a_root_that_is_not_a_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::write(&root, "not a directory").expect("writes a file");

        let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

        assert!(
            matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
        );
    }

    #[cfg(unix)]
    #[test]
    fn find_named_reports_a_root_below_a_file() {
        let directory = TempDir::new().expect("temp dir");
        let blocker = directory.path().join("blocker");
        fs::write(&blocker, "not a directory").expect("writes a file");
        let root = blocker.join("workbays");

        let error = find_named(&root, &slug("fix-retry")).expect_err("fails");

        assert!(
            matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
        );
    }

    #[test]
    fn find_named_reports_a_directory_without_a_manifest() {
        let directory = TempDir::new().expect("temp dir");
        let unknown = directory.path().join("notes");
        fs::create_dir_all(&unknown).expect("creates the directory");

        let error = find_named(directory.path(), &slug("notes")).expect_err("fails");

        assert!(matches!(error, Error::NotABay { path } if path == unknown));
    }

    #[test]
    fn require_bay_reports_a_manifest_that_is_not_a_file() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        fs::create_dir_all(bay.join(manifest::FILE_NAME))
            .expect("creates a directory as a manifest");

        let error = status(&bay).expect_err("fails");

        assert!(
            matches!(error, Error::ManifestNotAFile { path } if path == bay.join(manifest::FILE_NAME))
        );
    }

    #[cfg(unix)]
    #[test]
    fn status_reports_a_bay_it_cannot_inspect() {
        let directory = TempDir::new().expect("temp dir");
        let blocker = directory.path().join("blocker");
        fs::write(&blocker, "not a directory").expect("writes a file");
        let bay = blocker.join("fix-retry");

        let error = status(&bay).expect_err("fails");

        assert!(matches!(error, Error::ReadBay { path, .. } if path == bay));
    }

    #[cfg(unix)]
    #[test]
    fn require_bay_reports_a_symbolic_link_manifest() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        fs::create_dir_all(&bay).expect("creates the bay directory");
        let elsewhere = directory.path().join("manifest.json");
        fs::write(&elsewhere, "{}").expect("writes a file");
        symlink(&elsewhere, bay.join(manifest::FILE_NAME)).expect("links the manifest");

        let error = status(&bay).expect_err("fails");

        assert!(
            matches!(error, Error::ManifestIsSymbolicLink { path } if path == bay.join(manifest::FILE_NAME))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_in_the_root_is_not_a_bay() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let real = directory.path().join("real").join("fix-retry");
        write_bay(&real);
        fs::create_dir_all(&root).expect("creates the root");
        let link = root.join("fix-retry");
        symlink(&real, &link).expect("links the bay");

        let named = find_named(&root, &slug("fix-retry")).expect_err("fails");
        let containing = find_containing(&root, &real).expect_err("fails");

        assert!(matches!(named, Error::BayIsSymbolicLink { path } if path == link));
        assert!(
            matches!(containing, Error::NotInsideBay { .. }),
            "the bay's real directory is outside the root"
        );
    }

    #[test]
    fn finds_the_bay_when_the_working_directory_is_the_bay_itself() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        write_bay(&bay);

        assert_eq!(find_containing(directory.path(), &bay).expect("finds"), bay);
    }

    #[test]
    fn finds_the_bay_that_contains_a_directory_in_one_of_its_projects() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        write_bay(&bay);
        let nested = bay.join("project-x").join("src");
        fs::create_dir_all(&nested).expect("creates the nested directory");

        assert_eq!(
            find_containing(directory.path(), &nested).expect("finds"),
            bay
        );
    }

    #[test]
    fn find_containing_reports_the_root_as_holding_no_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates the root");

        let error = find_containing(&root, &root).expect_err("fails");

        assert!(matches!(error, Error::NotInsideBay { root: reported, .. } if reported == root));
    }

    #[test]
    fn find_containing_reports_a_directory_outside_the_root() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates the root");

        let error = find_containing(&root, directory.path()).expect_err("fails");

        assert!(matches!(error, Error::NotInsideBay { .. }));
    }

    #[test]
    fn find_containing_does_not_treat_a_sibling_of_the_root_as_below_it() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates the root");
        let sibling = directory.path().join("workbays-old").join("fix-retry");
        write_bay(&sibling);

        let error = find_containing(&root, &sibling).expect_err("fails");

        assert!(matches!(error, Error::NotInsideBay { .. }));
    }

    #[test]
    fn find_containing_reports_the_archive_as_holding_no_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry");
        write_bay(&archived);

        let error = find_containing(&root, &archived).expect_err("fails");

        assert!(
            matches!(error, Error::ArchiveIsNotABay { path } if path == root.join(ARCHIVE_DIRECTORY))
        );
    }

    #[test]
    fn find_containing_reports_a_top_directory_that_is_not_a_bay() {
        let directory = TempDir::new().expect("temp dir");
        let unknown = directory.path().join("notes");
        let nested = unknown.join("scratch");
        fs::create_dir_all(&nested).expect("creates the directories");

        let error = find_containing(directory.path(), &nested).expect_err("fails");

        assert!(matches!(error, Error::NotABay { path } if path == unknown));
    }

    #[cfg(unix)]
    #[test]
    fn find_containing_reports_a_bay_below_a_root_reached_through_a_symbolic_link() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let real = directory.path().join("real");
        let bay = real.join("fix-retry");
        write_bay(&bay);
        let nested = bay.join("notes");
        fs::create_dir_all(&nested).expect("creates the nested directory");
        let link = directory.path().join("workbays");
        symlink(&real, &link).expect("links the root");

        assert_eq!(
            find_containing(&link, &nested).expect("finds"),
            link.join("fix-retry")
        );
    }

    #[cfg(unix)]
    #[test]
    fn find_named_finds_a_bay_below_a_root_reached_through_a_symbolic_link() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let real = directory.path().join("real");
        let bay = real.join("fix-retry");
        write_bay(&bay);
        let link = directory.path().join("workbays");
        symlink(&real, &link).expect("links the root");

        assert_eq!(
            find_named(&link, &slug("fix-retry")).expect("finds"),
            link.join("fix-retry")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_the_root_names_the_bay_it_points_at() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("real-bay");
        write_bay(&bay);
        let alias = root.join("alias");
        symlink(&bay, &alias).expect("links the bay");

        assert_eq!(find_containing(&root, &alias).expect("finds"), bay);
    }

    #[cfg(unix)]
    #[test]
    fn a_working_directory_reached_through_a_symbolic_link_is_outside_the_bay() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let elsewhere = directory.path().join("elsewhere").join("project-x");
        fs::create_dir_all(&elsewhere).expect("creates the directory");
        symlink(&elsewhere, bay.join("project-x")).expect("links the project");

        // The operating system reports the resolved working directory, so the
        // bay cannot be recovered from a project that links out of it.
        let from = elsewhere.canonicalize().expect("resolves");
        let error = find_containing(&root, &from).expect_err("fails");

        assert!(matches!(error, Error::NotInsideBay { .. }));
    }

    #[test]
    fn status_reports_the_manifest_of_the_bay() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        write_bay(&bay);

        let status = status(&bay).expect("reports");

        assert_eq!(status.path, bay);
        assert_eq!(status.name, OsString::from("fix-retry"));
        assert_eq!(status.manifest.version, manifest::VERSION);
        assert_eq!(
            status.manifest.created_at.to_string(),
            "2026-11-16T05:12:34Z"
        );
        assert!(status.manifest.archived_at.is_none());
    }

    #[test]
    fn status_reports_a_missing_bay_before_reading_a_manifest() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");

        let error = status(&bay).expect_err("fails");

        assert!(matches!(error, Error::BayNotFound { path } if path == bay));
    }

    #[test]
    fn status_names_the_manifest_it_cannot_parse() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        fs::create_dir_all(&bay).expect("creates the bay directory");
        fs::write(bay.join(manifest::FILE_NAME), "not json").expect("writes the manifest");

        let error = status(&bay).expect_err("fails");

        assert!(
            matches!(error, Error::ParseManifest { path, .. } if path == bay.join(manifest::FILE_NAME))
        );
    }

    #[test]
    fn describes_the_bay_with_an_abbreviated_path() {
        let status = Status {
            path: PathBuf::from("/home/woba/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: manifest(),
            projects: Vec::new(),
        };

        assert_eq!(
            status.describe(Some(OsString::from("/home/woba"))),
            "✓ Bay fix-retry at ~/workbays/fix-retry, created 2026-11-16T05:12:34Z"
        );
    }

    #[test]
    fn describes_an_archived_bay_with_its_archive_date() {
        let mut manifest = manifest();
        manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
        let status = Status {
            path: PathBuf::from("/mnt/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest,
            projects: Vec::new(),
        };

        assert_eq!(
            status.describe(None),
            "✓ Bay fix-retry at /mnt/workbays/fix-retry, created 2026-11-16T05:12:34Z, archived 2026-11-20T01:02:03Z"
        );
    }

    #[test]
    fn json_names_the_bay_and_the_manifest_it_was_read_from() {
        let status = Status {
            path: PathBuf::from("/home/woba/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: manifest(),
            projects: Vec::new(),
        };

        let value: serde_json::Value =
            serde_json::from_str(&status.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "path": "/home/woba/workbays/fix-retry",
                "version": manifest::VERSION,
                "slug": "fix-retry",
                "created_at": "2026-11-16T05:12:34Z",
                "status": "clean",
                "projects": [],
            })
        );
    }

    #[test]
    fn json_records_the_archive_date_of_an_archived_bay() {
        let mut manifest = manifest();
        manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
        let status = Status {
            path: PathBuf::from("/mnt/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest,
            projects: Vec::new(),
        };

        let value: serde_json::Value =
            serde_json::from_str(&status.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value["archived_at"],
            serde_json::json!("2026-11-20T01:02:03Z")
        );
        assert_eq!(value.as_object().expect("an object").len(), 7);
    }

    #[test]
    fn a_bay_with_no_projects_is_safe_to_close() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("fix-retry");
        write_bay(&bay);
        fs::write(bay.join("notes.md"), "scratch").expect("writes a file");

        assert!(status(&bay).expect("reports").is_safe_to_close());
    }

    #[test]
    fn archive_stamp_is_compact_and_ordered() {
        let early: Timestamp = "2026-11-16T05:12:34Z".parse().expect("timestamp");
        let late: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");

        assert_eq!(archive_stamp(early), "20261116T051234Z");
        assert!(
            archive_stamp(early) < archive_stamp(late),
            "the archive date does not sort chronologically"
        );
    }

    #[test]
    fn close_moves_the_bay_into_the_archive() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        fs::write(bay.join("notes.md"), "scratch").expect("writes a file");
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

        let archived = close_at(&root, &bay, false, at).expect("archives");

        assert_eq!(
            archived.path,
            root.join(ARCHIVE_DIRECTORY)
                .join("20261120T010203Z-fix-retry")
        );
        assert!(!bay.exists(), "the bay was left in the root");
        assert_eq!(
            fs::read_to_string(archived.path.join("notes.md")).expect("reads"),
            "scratch"
        );
        assert_eq!(
            manifest::read(&archived.path).expect("reads").archived_at,
            Some(at)
        );
    }

    #[test]
    fn close_records_the_archive_date_in_the_manifest_and_the_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);

        let archived = close(&root, &bay, false).expect("archives");

        let archived_at = archived
            .manifest
            .archived_at
            .expect("the manifest records the archive date");
        assert_eq!(
            archived.path.file_name().expect("a name"),
            format!("{}-fix-retry", archive_stamp(archived_at)).as_str()
        );
        assert_eq!(
            manifest::read(&archived.path).expect("reads").archived_at,
            Some(archived_at)
        );
    }

    #[test]
    fn close_names_the_archive_after_the_bay_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let renamed = root.join("fix-retry-two");
        fs::rename(&bay, &renamed).expect("renames the bay");
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

        let archived = close_at(&root, &renamed, false, at).expect("archives");

        assert_eq!(
            archived.path.file_name().expect("a name"),
            "20261120T010203Z-fix-retry-two"
        );
        assert_eq!(archived.name, OsString::from("fix-retry-two"));
    }

    #[test]
    fn close_names_the_archive_directory_it_cannot_create() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        fs::write(root.join(ARCHIVE_DIRECTORY), "not a directory").expect("writes a file");
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

        let error = close_at(&root, &bay, false, at).expect_err("fails");

        assert!(
            matches!(error, Error::CreateArchive { path, .. } if path == root.join(ARCHIVE_DIRECTORY))
        );
        assert!(bay.is_dir(), "a failed close moved the bay");
    }

    #[test]
    fn close_uses_a_directory_name_that_is_not_a_slug() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("My Bay");
        write_bay(&bay);
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");
        let archive = root.join(ARCHIVE_DIRECTORY);

        let archived = close_at(&root, &bay, false, at).expect("archives");

        assert_eq!(
            archived.path.file_name().expect("a name"),
            "20261120T010203Z-My Bay"
        );
        assert_eq!(archived.path.parent(), Some(archive.as_path()));
        assert_eq!(archived.name, OsString::from("My Bay"));
    }

    #[test]
    fn close_reports_an_archive_name_the_filesystem_cannot_hold() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        // The archive name is the stamp and the bay's directory name, so this
        // bay's directory name is long enough to push it past the limit a
        // filesystem gives a directory entry. That is rejected while the
        // destination is checked, before the manifest is touched.
        let bay = root.join("a".repeat(250));
        write_bay(&bay);
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

        let error = close_at(&root, &bay, false, at).expect_err("fails");

        assert!(matches!(error, Error::ReadArchiveDestination { .. }));
        assert_eq!(
            manifest::read(&bay).expect("reads").archived_at,
            None,
            "the manifest was stamped before the archive name was checked"
        );
    }

    #[test]
    fn close_refuses_a_destination_that_already_exists() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");
        let occupied = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry");
        fs::create_dir_all(&occupied).expect("creates the occupied archive entry");

        let error = close_at(&root, &bay, false, at).expect_err("refuses");

        assert!(matches!(error, Error::ArchiveOccupied { path } if path == occupied));
        assert!(
            bay.join(manifest::FILE_NAME).is_file(),
            "a refused close moved the bay"
        );
        assert_eq!(
            manifest::read(&bay).expect("reads").archived_at,
            None,
            "a refused close recorded an archive date"
        );
    }

    #[test]
    fn a_bay_is_archived_only_once() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let at: Timestamp = "2026-11-20T01:02:03Z".parse().expect("timestamp");

        close_at(&root, &bay, false, at).expect("archives");
        let error = close_at(&root, &bay, false, at).expect_err("refuses the second close");

        assert!(matches!(error, Error::BayNotFound { path } if path == bay));
    }

    #[test]
    fn an_archive_name_strips_its_date() {
        assert_eq!(
            archive_name("20261120T010203Z-fix-retry").live_name(),
            "fix-retry"
        );
        assert_eq!(
            archive_name("20261120T010203Z-My Bay").live_name(),
            "My Bay"
        );
    }

    #[test]
    fn an_archive_name_without_a_date_is_used_whole() {
        assert_eq!(archive_name("fix-retry").live_name(), "fix-retry");
    }

    #[test]
    fn an_archive_name_only_strips_a_date_it_recognises() {
        for value in [
            "2026112-fix-retry",
            "20261120T010203-fix-retry",
            "2026112XT010203Z-fix-retry",
            "fix-retry-20261120T010203Z",
        ] {
            assert_eq!(archive_name(value).live_name(), value);
        }
    }

    #[test]
    fn rejects_archive_names_that_are_not_a_single_directory_name() {
        for value in [
            "",
            ".",
            "..",
            "a/b",
            "../escape",
            "/absolute",
            "20261120T010203Z-",
            "20261120T010203Z-..",
            "20261120T010203Z-a/b",
            "fix-retry/",
            "20261120T010203Z-fix-retry/",
            "fix-retry/.",
        ] {
            assert!(
                ArchiveName::parse(value).is_err(),
                "accepted {value:?} as an archive name"
            );
        }
    }

    #[test]
    fn restore_moves_the_bay_back_into_the_root() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = write_archived(&root, "20261120T010203Z-fix-retry");
        fs::write(archived.join("notes.md"), "scratch").expect("writes a file");

        let restored =
            restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect("restores the bay");

        assert_eq!(restored.path, root.join("fix-retry"));
        assert_eq!(restored.name, OsString::from("fix-retry"));
        assert!(!archived.exists(), "the archive entry was left behind");
        assert_eq!(
            fs::read_to_string(restored.path.join("notes.md")).expect("reads"),
            "scratch"
        );
    }

    #[test]
    fn restore_makes_the_manifest_live_again() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_archived(&root, "20261120T010203Z-fix-retry");

        let restored =
            restore(&root, &archive_name("20261120T010203Z-fix-retry")).expect("restores the bay");

        assert!(restored.manifest.archived_at.is_none());
        assert!(
            manifest::read(&restored.path)
                .expect("reads")
                .archived_at
                .is_none(),
            "the restored bay still records an archive date"
        );
    }

    #[test]
    fn restore_refuses_a_name_the_root_already_holds() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = write_archived(&root, "20261120T010203Z-fix-retry");
        write_bay(&root.join("fix-retry"));

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("refuses to restore over another bay");

        assert!(matches!(error, Error::RestoreOccupied { path } if path == root.join("fix-retry")));
        assert!(archived.is_dir(), "a refused restore moved the bay");
        assert!(
            !archived.join(manifest::LOCK_FILE_NAME).exists(),
            "a refused restore created a lock file in the archive"
        );
        assert_eq!(
            manifest::read(&archived).expect("reads").archived_at,
            archived_manifest().archived_at,
            "a refused restore made the archived bay live"
        );
    }

    #[test]
    fn restore_refuses_a_file_where_the_bay_belongs() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_archived(&root, "20261120T010203Z-fix-retry");
        fs::write(root.join("fix-retry"), "not a directory").expect("writes a file");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("refuses to restore over a file");

        assert!(matches!(error, Error::RestoreOccupied { path } if path == root.join("fix-retry")));
    }

    #[test]
    fn restore_uses_a_directory_name_that_is_not_a_slug() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_archived(&root, "20261120T010203Z-My Bay");

        let restored =
            restore(&root, &archive_name("20261120T010203Z-My Bay")).expect("restores the bay");

        assert_eq!(restored.path, root.join("My Bay"));
        assert_eq!(restored.name, OsString::from("My Bay"));
    }

    #[test]
    fn restore_of_an_entry_without_an_archive_date_keeps_its_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_archived(&root, "fix-retry");

        let restored = restore(&root, &archive_name("fix-retry")).expect("restores the bay");

        assert_eq!(restored.path, root.join("fix-retry"));
    }

    #[test]
    fn restore_refuses_an_empty_directory_where_the_bay_belongs() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = write_archived(&root, "20261120T010203Z-fix-retry");
        // A rename replaces an empty directory without complaint, which is why
        // the destination is checked before the move.
        fs::create_dir(root.join("fix-retry")).expect("creates an empty directory");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("refuses to restore over an empty directory");

        assert!(matches!(error, Error::RestoreOccupied { path } if path == root.join("fix-retry")));
        assert!(archived.is_dir(), "a refused restore moved the bay");
    }

    #[test]
    fn restore_clears_an_archive_date_that_is_already_absent() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry");
        fs::create_dir_all(&archived).expect("creates the archive entry");
        // What a restore that failed at the rename leaves behind.
        manifest::write(&archived, &manifest()).expect("writes a live manifest");

        let restored = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect("restores the entry");

        assert_eq!(restored.path, root.join("fix-retry"));
        assert!(
            manifest::read(&restored.path)
                .expect("reads")
                .archived_at
                .is_none()
        );
    }

    #[test]
    fn restore_names_the_root_when_it_is_missing() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let entry = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("reports the missing root");

        assert!(
            matches!(error, Error::WorkbaysRootNotDirectory { path, root: reported }
                if path == entry && reported == root),
            "a missing root was reported as a missing bay"
        );
    }

    #[test]
    fn restore_reports_a_root_that_is_not_a_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::write(&root, "not a directory").expect("writes a file");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("reports the root");

        assert!(
            matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
        );
    }

    #[cfg(unix)]
    #[test]
    fn restore_reports_a_root_below_a_file() {
        let directory = TempDir::new().expect("temp dir");
        let blocker = directory.path().join("blocker");
        fs::write(&blocker, "not a directory").expect("writes a file");
        let root = blocker.join("workbays");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("reports the root");

        assert!(
            matches!(error, Error::WorkbaysRootNotDirectory { root: reported, .. } if reported == root)
        );
    }

    #[test]
    fn restore_reports_an_archive_entry_that_is_not_there() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(root.join(ARCHIVE_DIRECTORY)).expect("creates the archive");
        let missing = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("reports the missing entry");

        assert!(matches!(error, Error::BayNotFound { path } if path == missing));
    }

    #[test]
    fn restore_reports_an_archive_entry_that_is_not_a_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let not_a_bay = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261120T010203Z-fix-retry");
        fs::create_dir_all(&not_a_bay).expect("creates the directory");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("reports an entry that is not a bay");

        assert!(matches!(error, Error::NotABay { path } if path == not_a_bay));
    }

    #[cfg(unix)]
    #[test]
    fn restore_refuses_a_symbolic_link_in_the_archive() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let real = directory.path().join("elsewhere");
        write_bay(&real);
        let archive = root.join(ARCHIVE_DIRECTORY);
        fs::create_dir_all(&archive).expect("creates the archive");
        let link = archive.join("20261120T010203Z-fix-retry");
        symlink(&real, &link).expect("links the bay");

        let error = restore(&root, &archive_name("20261120T010203Z-fix-retry"))
            .expect_err("refuses to restore a link");

        assert!(matches!(error, Error::BayIsSymbolicLink { path } if path == link));
    }

    #[test]
    fn describes_the_restored_bay_with_an_abbreviated_path() {
        let restored = Restored {
            path: PathBuf::from("/home/woba/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: manifest(),
        };

        assert_eq!(
            restored.describe(Some(OsString::from("/home/woba"))),
            "✓ Restored bay fix-retry to ~/workbays/fix-retry"
        );
    }

    #[test]
    fn json_names_the_restored_bay_without_an_archive_date() {
        let restored = Restored {
            path: PathBuf::from("/home/woba/workbays/fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: manifest(),
        };

        let value: serde_json::Value =
            serde_json::from_str(&restored.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "path": "/home/woba/workbays/fix-retry",
                "version": manifest::VERSION,
                "slug": "fix-retry",
                "created_at": "2026-11-16T05:12:34Z",
            })
        );
    }

    #[test]
    fn contains_recognises_a_bay_and_the_directories_below_it() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let nested = bay.join("project-x").join("src");
        fs::create_dir_all(&nested).expect("creates the nested directory");
        let sibling = root.join("fix-retry-two");
        write_bay(&sibling);

        assert!(contains(&bay, &bay));
        assert!(contains(&bay, &nested));
        assert!(!contains(&bay, &sibling));
        assert!(!contains(&bay, &root));
    }

    #[test]
    fn describes_the_archived_bay_with_an_abbreviated_path() {
        let archived = Archived {
            path: PathBuf::from("/home/woba/workbays/.archive/20261120T010203Z-fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: archived_manifest(),
            discarded: None,
            warnings: Vec::new(),
        };

        assert_eq!(
            archived.describe(Some(OsString::from("/home/woba"))),
            "✓ Archived bay fix-retry to ~/workbays/.archive/20261120T010203Z-fix-retry"
        );
    }

    #[test]
    fn json_names_the_archive_and_the_manifest_written_to_it() {
        let archived = Archived {
            path: PathBuf::from("/home/woba/workbays/.archive/20261120T010203Z-fix-retry"),
            name: OsString::from("fix-retry"),
            manifest: archived_manifest(),
            discarded: None,
            warnings: Vec::new(),
        };

        let value: serde_json::Value =
            serde_json::from_str(&archived.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "path": "/home/woba/workbays/.archive/20261120T010203Z-fix-retry",
                "version": manifest::VERSION,
                "slug": "fix-retry",
                "created_at": "2026-11-16T05:12:34Z",
                "archived_at": "2026-11-20T01:02:03Z",
                "discarded": null,
                "warnings": [],
            })
        );
    }

    #[test]
    fn abbreviates_a_path_under_the_home_directory() {
        let home = Some(OsString::from("/home/woba"));

        assert_eq!(
            abbreviate_home(Path::new("/home/woba/workbays/fix-retry"), home.clone()),
            "~/workbays/fix-retry"
        );
        assert_eq!(abbreviate_home(Path::new("/home/woba"), home), "~");
    }

    #[test]
    fn leaves_a_path_outside_the_home_directory_alone() {
        let home = Some(OsString::from("/home/woba"));

        for path in ["/mnt/workbays/fix-retry", "/home/woba2/workbays"] {
            assert_eq!(abbreviate_home(Path::new(path), home.clone()), path);
        }
    }

    #[test]
    fn leaves_a_path_alone_without_a_usable_home() {
        for home in [None, Some(OsString::new()), Some(OsString::from("."))] {
            assert_eq!(
                abbreviate_home(Path::new("/home/woba/workbays"), home),
                "/home/woba/workbays"
            );
        }
    }

    /// The directory names of the bays in a listing, in the order it reports
    /// them.
    fn names(listing: &Listing) -> Vec<String> {
        listing
            .bays
            .iter()
            .map(|bay| bay_name(&bay.path).to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn lists_live_bays_in_name_order() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_bay(&root.join("zebra"));
        write_bay(&root.join("alpha"));
        write_archived(&root, "20261117T221412Z-archived");
        fs::write(root.join("notes.md"), "notes\n").expect("writes a file");

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(names(&listing), ["alpha", "zebra"]);
        assert!(listing.warnings.is_empty());
    }

    #[test]
    fn lists_archived_bays_in_name_order() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_archived(&root, "20261130T090500Z-later");
        write_archived(&root, "20261117T221412Z-earlier");
        write_bay(&root.join("live"));

        let listing = list(&root, Location::Archive, None).expect("lists");

        assert_eq!(
            names(&listing),
            ["20261117T221412Z-earlier", "20261130T090500Z-later"]
        );
        assert!(listing.warnings.is_empty());
    }

    #[test]
    fn describes_a_live_listing_as_a_table() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_bay(&root.join("zebra"));
        write_bay(&root.join("alpha"));

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(
            listing.describe(None),
            format!(
                "  Name   Created     Summary\n  alpha  2026-11-16  -\n  zebra  2026-11-16  -\n\n2 bays in {}",
                root.display()
            )
        );
    }

    #[test]
    fn describes_an_archived_listing_with_the_restore_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = write_archived(&root, "20261117T221412Z-fix-retry");

        let listing = list(&root, Location::Archive, None).expect("lists");

        assert_eq!(
            listing.describe(None),
            format!(
                "  Name                        Archived    Summary\n  20261117T221412Z-fix-retry  2026-11-20  -\n\n1 archived bay in {}",
                root.join(ARCHIVE_DIRECTORY).display()
            )
        );
        assert_eq!(listing.bays[0].path, archived);
    }

    #[test]
    fn describes_an_empty_listing() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        assert_eq!(
            list(&root, Location::Root, None)
                .expect("lists")
                .describe(None),
            format!("No bays in {}", root.display())
        );
        assert_eq!(
            list(&root, Location::Archive, None)
                .expect("lists")
                .describe(None),
            format!(
                "No archived bays in {}",
                root.join(ARCHIVE_DIRECTORY).display()
            )
        );
    }

    #[test]
    fn a_missing_root_is_an_empty_listing_that_creates_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let listing = list(&root, Location::Root, None).expect("lists");

        assert!(listing.bays.is_empty());
        assert!(listing.warnings.is_empty());
        assert!(!root.exists(), "listing created the root");
    }

    #[test]
    fn a_missing_archive_is_an_empty_listing_that_creates_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates the root");

        let listing = list(&root, Location::Archive, None).expect("lists");

        assert!(listing.bays.is_empty());
        assert!(listing.warnings.is_empty());
        assert!(!root.join(ARCHIVE_DIRECTORY).exists());
    }

    #[test]
    fn a_root_that_is_not_a_directory_is_an_error() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::write(&root, "not a directory").expect("writes a file");

        let error = list(&root, Location::Root, None).expect_err("fails");

        assert!(matches!(error, Error::ReadBay { path, .. } if path == root));
    }

    #[test]
    fn lists_a_live_bay_with_a_dot_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_bay(&root.join(".hidden"));

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(names(&listing), [".hidden"]);
        assert!(listing.warnings.is_empty());
    }

    #[test]
    fn an_archive_that_is_not_a_directory_is_an_error() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(&root).expect("creates the root");
        let archive = root.join(ARCHIVE_DIRECTORY);
        fs::write(&archive, "not a directory").expect("writes a file");

        let error = list(&root, Location::Archive, None).expect_err("fails");

        assert!(matches!(error, Error::ReadBay { path, .. } if path == archive));
    }

    #[test]
    fn warns_about_a_directory_that_is_not_a_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let stray = root.join("stray");
        fs::create_dir_all(&stray).expect("creates the directory");
        write_bay(&root.join("fix-retry"));

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(names(&listing), ["fix-retry"]);
        assert_eq!(listing.warnings.len(), 1);
        assert!(
            listing.warnings[0].contains("the directory has no workbay.json manifest"),
            "{}",
            listing.warnings[0]
        );
    }

    #[test]
    fn warns_about_a_dot_directory_that_is_not_a_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(root.join(".git")).expect("creates the directory");
        write_bay(&root.join("fix-retry"));

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(names(&listing), ["fix-retry"]);
        assert_eq!(listing.warnings.len(), 1);
        assert!(
            listing.warnings[0].contains(".git")
                && listing.warnings[0].contains("the directory has no workbay.json manifest"),
            "{}",
            listing.warnings[0]
        );
    }

    #[cfg(unix)]
    #[test]
    fn warns_about_a_symbolic_link_in_the_root() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let real = root.join("fix-retry");
        write_bay(&real);
        symlink(&real, root.join("linked")).expect("links the bay");

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(names(&listing), ["fix-retry"]);
        assert_eq!(listing.warnings.len(), 1);
        assert!(
            listing.warnings[0].contains("symbolic link"),
            "{}",
            listing.warnings[0]
        );
    }

    #[test]
    fn warns_about_a_manifest_it_cannot_parse() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let broken = root.join("broken");
        write_bay(&broken);
        fs::write(broken.join(manifest::FILE_NAME), "not json").expect("writes the manifest");

        let listing = list(&root, Location::Root, None).expect("lists");

        assert!(listing.bays.is_empty());
        assert_eq!(listing.warnings.len(), 1);
        assert!(
            listing.warnings[0].contains("parsing manifest"),
            "{}",
            listing.warnings[0]
        );
    }

    #[test]
    fn warns_about_a_live_bay_that_records_an_archive_date() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let stale = root.join("fix-retry");
        fs::create_dir_all(&stale).expect("creates the bay");
        manifest::write(&stale, &archived_manifest()).expect("writes the manifest");

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(names(&listing), ["fix-retry"]);
        assert_eq!(listing.warnings.len(), 1);
        assert!(
            listing.warnings[0].contains("close it again to repair it"),
            "{}",
            listing.warnings[0]
        );
    }

    #[test]
    fn warns_about_an_archived_bay_that_records_no_archive_date() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = root
            .join(ARCHIVE_DIRECTORY)
            .join("20261117T221412Z-fix-retry");
        fs::create_dir_all(&archived).expect("creates the archive entry");
        manifest::write(&archived, &manifest()).expect("writes the manifest");

        let listing = list(&root, Location::Archive, None).expect("lists");

        assert_eq!(names(&listing), ["20261117T221412Z-fix-retry"]);
        assert_eq!(listing.warnings.len(), 1);
        assert!(
            listing.warnings[0].contains("records no archive date"),
            "{}",
            listing.warnings[0]
        );
        assert!(
            listing
                .describe(None)
                .contains("20261117T221412Z-fix-retry  -           -\n"),
            "{}",
            listing.describe(None)
        );
    }

    #[test]
    fn marks_the_bay_that_holds_the_working_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let project = bay.join("project-x").join("src");
        fs::create_dir_all(&project).expect("creates the nested directory");

        let listing = list(&root, Location::Root, Some(&project)).expect("lists");

        assert!(listing.describe(None).contains("@ fix-retry"));
    }

    #[test]
    fn does_not_mark_a_bay_that_does_not_hold_the_working_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let sibling = root.join("other-bay");
        write_bay(&sibling);

        let listing = list(&root, Location::Root, Some(&sibling)).expect("lists");

        assert!(!listing.describe(None).contains("@ fix-retry"));
    }

    #[test]
    fn marks_the_archived_bay_that_holds_the_working_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = write_archived(&root, "20261117T221412Z-fix-retry");

        let listing = list(&root, Location::Archive, Some(&archived)).expect("lists");

        assert!(
            listing
                .describe(None)
                .contains("@ 20261117T221412Z-fix-retry")
        );
    }

    #[test]
    fn sorts_the_warnings_it_reports() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::create_dir_all(root.join("zebra")).expect("creates the directory");
        fs::create_dir_all(root.join("alpha")).expect("creates the directory");

        let listing = list(&root, Location::Root, None).expect("lists");

        assert_eq!(listing.warnings.len(), 2);
        assert!(
            listing.warnings[0].contains("alpha"),
            "{}",
            listing.warnings[0]
        );
        assert!(
            listing.warnings[1].contains("zebra"),
            "{}",
            listing.warnings[1]
        );
    }

    #[test]
    fn json_lists_the_bays_as_an_array() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_bay(&root.join("fix-retry"));

        let value: serde_json::Value = serde_json::from_str(
            &list(&root, Location::Root, None)
                .expect("lists")
                .to_json()
                .expect("renders"),
        )
        .expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "bays": [{
                    "path": root.join("fix-retry"),
                    "version": manifest::VERSION,
                    "slug": "fix-retry",
                    "created_at": "2026-11-16T05:12:34Z",
                }],
            })
        );
    }

    #[test]
    fn json_names_an_archived_bay_without_its_archive_date() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archived = write_archived(&root, "20261117T221412Z-fix-retry");

        let value: serde_json::Value = serde_json::from_str(
            &list(&root, Location::Archive, None)
                .expect("lists")
                .to_json()
                .expect("renders"),
        )
        .expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "bays": [{
                    "path": archived,
                    "version": manifest::VERSION,
                    "slug": "fix-retry",
                    "created_at": "2026-11-16T05:12:34Z",
                    "archived_at": "2026-11-20T01:02:03Z",
                }],
            })
        );
    }

    #[test]
    fn json_uses_an_archive_name_without_a_stamp_whole() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        write_archived(&root, "manual-entry");

        let value: serde_json::Value = serde_json::from_str(
            &list(&root, Location::Archive, None)
                .expect("lists")
                .to_json()
                .expect("renders"),
        )
        .expect("parses");

        assert_eq!(value["bays"][0]["slug"], serde_json::json!("manual-entry"));
    }

    #[test]
    fn json_lists_no_bays_as_an_empty_array() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let value: serde_json::Value = serde_json::from_str(
            &list(&root, Location::Root, None)
                .expect("lists")
                .to_json()
                .expect("renders"),
        )
        .expect("parses");

        assert_eq!(value, serde_json::json!({"bays": []}));
    }
    /// Creates an archived bay with a chosen archive date, or none.
    fn archived_entry(root: &Path, name: &str, archived_at: Option<&str>) -> PathBuf {
        let path = root.join(ARCHIVE_DIRECTORY).join(name);
        fs::create_dir_all(&path).expect("creates the archive entry");
        let mut manifest = manifest();
        manifest.archived_at = archived_at.map(|at| at.parse().expect("a timestamp"));
        manifest::write(&path, &manifest).expect("writes the manifest");
        path
    }

    #[test]
    fn prune_cutoff_subtracts_days_from_the_run_instant() {
        let now: Timestamp = "2026-12-20T12:00:00Z".parse().expect("timestamp");

        assert_eq!(prune_cutoff(now, 30).to_string(), "2026-11-20T12:00:00Z");
        assert_eq!(prune_cutoff(now, 1).to_string(), "2026-12-19T12:00:00Z");
        assert_eq!(prune_cutoff(now, u64::MAX), Timestamp::MIN);
    }

    #[test]
    fn plan_prune_keeps_a_missing_archive_and_creates_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");

        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        assert!(plan.bays.is_empty());
        assert!(plan.warnings.is_empty());
        assert!(!root.join(ARCHIVE_DIRECTORY).exists());
    }

    #[test]
    fn plan_prune_selects_only_bays_archived_before_the_cutoff() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-11-20T12:00:00Z".parse().expect("timestamp");
        let older = archived_entry(
            &root,
            "20261120T115959Z-older",
            Some("2026-11-20T11:59:59Z"),
        );
        let equal = archived_entry(
            &root,
            "20261120T120000Z-equal",
            Some("2026-11-20T12:00:00Z"),
        );
        let newer = archived_entry(
            &root,
            "20261120T120001Z-newer",
            Some("2026-11-20T12:00:01Z"),
        );

        let plan = plan_prune(&root, cutoff, 3, None).expect("plans");

        let names: Vec<&str> = plan
            .bays
            .iter()
            .map(|bay| bay.name.to_str().expect("a name"))
            .collect();
        assert_eq!(names, ["older"]);
        assert_eq!(plan.bays[0].path, older);
        assert!(equal.exists());
        assert!(newer.exists());
    }

    #[test]
    fn plan_prune_ages_bays_by_the_manifest_not_the_directory_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        archived_entry(
            &root,
            "20200101T000000Z-old-stamp-recent-manifest",
            Some("2026-12-10T00:00:00Z"),
        );
        archived_entry(
            &root,
            "20261219T000000Z-recent-stamp-old-manifest",
            Some("2026-01-01T00:00:00Z"),
        );

        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        assert_eq!(plan.bays.len(), 1);
        assert_eq!(
            plan.bays[0].name.to_str().expect("a name"),
            "recent-stamp-old-manifest"
        );
    }

    #[test]
    fn plan_prune_reports_and_keeps_entries_it_cannot_age() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let archive = root.join(ARCHIVE_DIRECTORY);
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        fs::create_dir_all(archive.join("not-a-bay")).expect("creates a stray directory");
        fs::write(archive.join("loose-file"), "stray").expect("creates a stray file");
        let no_date = archived_entry(&root, "20200101T000000Z-no-date", None);
        let corrupt = archive.join("20200101T000000Z-corrupt");
        fs::create_dir_all(&corrupt).expect("creates the corrupt archive entry");
        fs::write(corrupt.join(manifest::FILE_NAME), "not json").expect("writes a bad manifest");

        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        assert!(plan.bays.is_empty());
        assert!(archive.join("not-a-bay").exists());
        assert!(archive.join("loose-file").exists());
        assert!(no_date.exists());
        assert!(corrupt.exists());
        assert!(
            plan.warnings
                .iter()
                .any(|warning| warning.contains("records no archive date")),
            "missing archive date was not reported: {:?}",
            plan.warnings
        );
        assert!(
            plan.warnings
                .iter()
                .any(|warning| warning.contains("parsing manifest")),
            "corrupt manifest was not reported: {:?}",
            plan.warnings
        );
        assert!(
            plan.warnings
                .iter()
                .any(|warning| warning.contains("no workbay.json manifest")),
            "non-bay directory was not reported: {:?}",
            plan.warnings
        );
        assert!(
            plan.warnings
                .iter()
                .any(|warning| warning.contains("loose-file")),
            "stray file was not reported: {:?}",
            plan.warnings
        );
    }

    #[cfg(unix)]
    #[test]
    fn plan_prune_reports_a_symlinked_entry_and_leaves_it_alone() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let target = archived_entry(
            directory.path(),
            "20200101T000000Z-outside",
            Some("2026-01-01T00:00:00Z"),
        );
        let link = root.join(ARCHIVE_DIRECTORY).join("linked");
        fs::create_dir_all(link.parent().expect("has parent")).expect("creates the archive");
        symlink(&target, &link).expect("creates the symlink");

        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        assert!(plan.bays.is_empty());
        assert!(link.symlink_metadata().is_ok());
        assert!(target.exists());
        assert!(
            plan.warnings
                .iter()
                .any(|warning| warning.contains("symbolic link")),
            "symlink was not reported: {:?}",
            plan.warnings
        );
    }

    #[test]
    fn plan_prune_orders_candidates_by_archive_directory_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        archived_entry(
            &root,
            "20260102T000000Z-second",
            Some("2026-01-02T00:00:00Z"),
        );
        archived_entry(
            &root,
            "20260101T000000Z-first",
            Some("2026-01-01T00:00:00Z"),
        );

        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        let names: Vec<&str> = plan
            .bays
            .iter()
            .map(|bay| bay.name.to_str().expect("a name"))
            .collect();
        assert_eq!(names, ["first", "second"]);
    }

    #[test]
    fn plan_prune_warns_when_the_working_directory_is_inside_a_candidate() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let bay = archived_entry(
            &root,
            "20260101T000000Z-fix-retry",
            Some("2026-01-01T00:00:00Z"),
        );
        let inside = bay.join("project").join("src");
        fs::create_dir_all(&inside).expect("creates a directory inside the bay");

        let plan = plan_prune(&root, cutoff, 30, Some(&inside)).expect("plans");

        assert!(
            plan.warnings.iter().any(|warning| warning
                .contains("the working directory is inside archived bay fix-retry")
                && warning.contains("pruning removes")),
            "working directory inside the candidate was not reported: {:?}",
            plan.warnings
        );
    }

    #[test]
    fn execute_dry_run_reports_the_plan_without_removing_anything() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let old = archived_entry(&root, "20260101T000000Z-old", Some("2026-01-01T00:00:00Z"));
        let recent = archived_entry(
            &root,
            "20261219T000000Z-recent",
            Some("2026-12-19T00:00:00Z"),
        );
        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        let pruned = plan.execute(true).expect("reports");

        assert!(pruned.dry_run);
        assert_eq!(pruned.bays.len(), 1);
        assert_eq!(old, pruned.bays[0].path);
        assert!(old.exists());
        assert!(recent.exists());
    }

    #[test]
    fn execute_removes_only_the_planned_bays() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let old = archived_entry(&root, "20260101T000000Z-old", Some("2026-01-01T00:00:00Z"));
        let recent = archived_entry(
            &root,
            "20261219T000000Z-recent",
            Some("2026-12-19T00:00:00Z"),
        );
        let stray = root.join(ARCHIVE_DIRECTORY).join("stray");
        fs::create_dir_all(&stray).expect("creates a stray directory");
        let plan = plan_prune(&root, cutoff, 30, None).expect("plans");

        let pruned = plan.execute(false).expect("prunes");

        assert!(!pruned.dry_run);
        assert_eq!(pruned.bays.len(), 1);
        assert!(!old.exists());
        assert!(recent.exists());
        assert!(stray.exists());
        assert!(root.join(ARCHIVE_DIRECTORY).is_dir());
    }

    #[test]
    fn execute_stops_at_the_first_failure_and_names_what_was_removed() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let first = archived_entry(
            &root,
            "20260101T000000Z-first",
            Some("2026-01-01T00:00:00Z"),
        );
        archived_entry(
            &root,
            "20260102T000000Z-second",
            Some("2026-01-02T00:00:00Z"),
        );
        let mut plan = plan_prune(&root, cutoff, 30, None).expect("plans");
        assert_eq!(plan.bays.len(), 2);
        let missing = root.join(ARCHIVE_DIRECTORY).join("missing");
        plan.bays[1].path = missing.clone();

        let error = plan.execute(false).expect_err("fails");

        assert!(!first.exists());
        match error {
            Error::RemoveArchivedBay { path, removed, .. } => {
                assert_eq!(path, missing);
                assert_eq!(removed, "20260101T000000Z-first");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn describe_reports_dry_run_and_real_prunes() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let old = archived_entry(
            &root,
            "20260101T000000Z-fix-retry",
            Some("2026-01-01T00:00:00Z"),
        );
        let archive = root.join(ARCHIVE_DIRECTORY);

        let dry = plan_prune(&root, cutoff, 30, None)
            .expect("plans")
            .execute(true)
            .expect("reports");
        assert_eq!(
            dry.describe(None),
            format!(
                "Would prune archived bay fix-retry at {}\nWould prune 1 archived bay older than 30 days from {}",
                old.display(),
                archive.display()
            )
        );

        let real = plan_prune(&root, cutoff, 30, None)
            .expect("plans")
            .execute(false)
            .expect("prunes");
        assert_eq!(
            real.describe(None),
            format!(
                "✓ Pruned archived bay fix-retry at {}\nPruned 1 archived bay older than 30 days from {}",
                old.display(),
                archive.display()
            )
        );
    }

    #[test]
    fn describe_says_when_nothing_is_old_enough() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let pruned = plan_prune(&root, cutoff, 1, None)
            .expect("plans")
            .execute(true)
            .expect("reports");

        assert_eq!(
            pruned.describe(None),
            format!(
                "No archived bays older than 1 day in {}",
                root.join(ARCHIVE_DIRECTORY).display()
            )
        );
    }

    #[test]
    fn json_reports_the_run_and_the_bays_it_selected() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let cutoff: Timestamp = "2026-12-01T00:00:00Z".parse().expect("timestamp");
        let old = archived_entry(
            &root,
            "20260101T000000Z-fix-retry",
            Some("2026-01-01T00:00:00Z"),
        );
        let pruned = plan_prune(&root, cutoff, 30, None)
            .expect("plans")
            .execute(true)
            .expect("reports");

        let value: serde_json::Value =
            serde_json::from_str(&pruned.to_json().expect("renders")).expect("parses");

        assert_eq!(
            value,
            serde_json::json!({
                "dry_run": true,
                "days": 30,
                "cutoff": "2026-12-01T00:00:00Z",
                "archive": root.join(ARCHIVE_DIRECTORY),
                "bays": [{
                    "path": old,
                    "version": manifest::VERSION,
                    "slug": "fix-retry",
                    "created_at": "2026-11-16T05:12:34Z",
                    "archived_at": "2026-01-01T00:00:00Z",
                }],
                "warnings": [],
            })
        );
    }

    #[test]
    fn create_records_summary_and_description_and_creates_the_lock_file() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");

        let created = create(
            &root,
            &slug("fix-retry"),
            Some("Retry failed imports"),
            Some("First line\nSecond line"),
        )
        .expect("creates");

        assert_eq!(
            created.manifest.summary.as_deref(),
            Some("Retry failed imports")
        );
        assert_eq!(
            created.manifest.description.as_deref(),
            Some("First line\nSecond line")
        );
        assert!(created.path.join(manifest::LOCK_FILE_NAME).is_file());
        let read = manifest::read(&created.path).expect("reads");
        assert_eq!(read.summary.as_deref(), Some("Retry failed imports"));
        assert_eq!(read.description.as_deref(), Some("First line\nSecond line"));
    }

    #[test]
    fn setting_and_clearing_fields_preserves_the_other_and_unknown_fields() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let mut manifest = manifest::read(&bay).expect("reads");
        manifest
            .unknown
            .insert("notes".to_owned(), serde_json::json!(["handover"]));
        manifest::write(&bay, &manifest).expect("writes");
        assert!(!bay.join(manifest::LOCK_FILE_NAME).exists());

        let details = set_summary(&bay, "Retry failed imports").expect("sets summary");
        assert_eq!(details.summary(), Some("Retry failed imports"));
        assert!(bay.join(manifest::LOCK_FILE_NAME).is_file());

        let details = set_description(&bay, "Long prose").expect("sets description");
        assert_eq!(details.summary(), Some("Retry failed imports"));
        assert_eq!(details.description(), Some("Long prose"));

        let details = clear_summary(&bay).expect("clears summary");
        assert_eq!(details.summary(), None);
        assert_eq!(details.description(), Some("Long prose"));

        let read = manifest::read(&bay).expect("reads");
        assert_eq!(read.summary, None);
        assert_eq!(read.description.as_deref(), Some("Long prose"));
        assert_eq!(read.unknown["notes"], serde_json::json!(["handover"]));

        let details = clear_description(&bay).expect("clears description");
        assert_eq!(details.description(), None);
    }

    #[test]
    fn close_and_restore_keep_summary_and_description() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        set_summary(&bay, "Retry failed imports").expect("sets summary");
        set_description(&bay, "Long prose").expect("sets description");

        let archived = close(&root, &bay, false).expect("archives");
        assert_eq!(
            archived.manifest.summary.as_deref(),
            Some("Retry failed imports")
        );
        assert_eq!(archived.manifest.description.as_deref(), Some("Long prose"));
        assert!(archived.path.join(manifest::LOCK_FILE_NAME).is_file());

        let name = archive_name(
            archived
                .path
                .file_name()
                .expect("archive entry has a name")
                .to_str()
                .expect("name is UTF-8"),
        );
        let restored = restore(&root, &name).expect("restores");
        assert_eq!(
            restored.manifest.summary.as_deref(),
            Some("Retry failed imports")
        );
        assert_eq!(restored.manifest.description.as_deref(), Some("Long prose"));
        assert!(
            restored.path.join(manifest::LOCK_FILE_NAME).is_file(),
            "the lock file did not move back with the restored bay"
        );
    }

    #[test]
    fn close_and_restore_of_a_lockless_bay_preserve_fields_and_move_the_lock() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let mut manifest = manifest::read(&bay).expect("reads");
        manifest.summary = Some("Retry failed imports".to_owned());
        manifest.description = Some("Long prose".to_owned());
        manifest
            .unknown
            .insert("notes".to_owned(), serde_json::json!(["handover"]));
        manifest::write(&bay, &manifest).expect("writes");
        assert!(!bay.join(manifest::LOCK_FILE_NAME).exists());

        let archived = close(&root, &bay, false).expect("archives");
        assert!(archived.path.join(manifest::LOCK_FILE_NAME).is_file());
        assert_eq!(
            archived.manifest.summary.as_deref(),
            Some("Retry failed imports")
        );
        assert_eq!(archived.manifest.description.as_deref(), Some("Long prose"));
        assert_eq!(
            archived.manifest.unknown["notes"],
            serde_json::json!(["handover"])
        );

        let name = archive_name(
            archived
                .path
                .file_name()
                .expect("archive entry has a name")
                .to_str()
                .expect("name is UTF-8"),
        );
        let restored = restore(&root, &name).expect("restores");
        assert!(restored.path.join(manifest::LOCK_FILE_NAME).is_file());
        assert_eq!(
            restored.manifest.summary.as_deref(),
            Some("Retry failed imports")
        );
        assert_eq!(restored.manifest.description.as_deref(), Some("Long prose"));
        assert_eq!(
            restored.manifest.unknown["notes"],
            serde_json::json!(["handover"])
        );
    }

    #[test]
    fn close_keeps_descriptions_updated_after_the_status_check() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);
        let status = status(&bay).expect("checks the bay");
        assert!(status.manifest.summary.is_none());
        assert!(status.manifest.description.is_none());

        set_summary(&bay, "Updated summary").expect("sets summary");
        set_description(&bay, "Updated\nDescription").expect("sets description");

        let archived = close_from_status(&root, status, false, now_to_the_second())
            .expect("archives from the stale status");
        assert_eq!(
            archived.manifest.summary.as_deref(),
            Some("Updated summary")
        );
        assert_eq!(
            archived.manifest.description.as_deref(),
            Some("Updated\nDescription")
        );
        let read = manifest::read(&archived.path).expect("reads archived manifest");
        assert_eq!(read.summary.as_deref(), Some("Updated summary"));
        assert_eq!(read.description.as_deref(), Some("Updated\nDescription"));
    }

    #[test]
    fn concurrent_field_updates_preserve_both_fields() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);

        for round in 0..10 {
            let summary = format!("Summary {round}");
            let description = format!("Description {round}");
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
            std::thread::scope(|scope| {
                let summary_writer = {
                    let barrier = std::sync::Arc::clone(&barrier);
                    let bay = &bay;
                    let summary = &summary;
                    scope.spawn(move || {
                        barrier.wait();
                        set_summary(bay, summary).expect("sets summary");
                    })
                };
                let description_writer = {
                    let barrier = std::sync::Arc::clone(&barrier);
                    let bay = &bay;
                    let description = &description;
                    scope.spawn(move || {
                        barrier.wait();
                        set_description(bay, description).expect("sets description");
                    })
                };
                barrier.wait();
                summary_writer
                    .join()
                    .expect("summary writer does not panic");
                description_writer
                    .join()
                    .expect("description writer does not panic");
            });

            let read = manifest::read(&bay).expect("reads");
            assert_eq!(read.summary.as_deref(), Some(summary.as_str()));
            assert_eq!(read.description.as_deref(), Some(description.as_str()));
        }
    }

    #[test]
    fn public_mutations_validate_and_trim_descriptions() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let bay = root.join("fix-retry");
        write_bay(&bay);

        let error = set_summary(&bay, "line\nbreak").expect_err("rejects summary break");
        assert!(matches!(error, Error::SummaryControlCharacter));
        let error = set_description(&bay, "bad\u{7}").expect_err("rejects description control");
        assert!(matches!(error, Error::DescriptionControlCharacter));
        assert!(
            !bay.join(manifest::LOCK_FILE_NAME).exists(),
            "an invalid set created a lock file"
        );

        let details = set_summary(&bay, "  Trimmed summary  ").expect("sets summary");
        assert_eq!(details.summary(), Some("Trimmed summary"));
        assert_eq!(
            manifest::read(&bay).expect("reads").summary.as_deref(),
            Some("Trimmed summary")
        );

        let new_root = directory.path().join("other-workbays");
        let error = create(&new_root, &slug("bad-summary"), Some("bad\nline"), None)
            .expect_err("rejects summary");
        assert!(matches!(error, Error::SummaryControlCharacter));
        let error = create(&new_root, &slug("bad-description"), None, Some("bad\u{7}"))
            .expect_err("rejects description");
        assert!(matches!(error, Error::DescriptionControlCharacter));
        assert!(!new_root.exists(), "invalid create left the root behind");

        let created = create(
            &new_root,
            &slug("fix-retry"),
            Some("  Summary  "),
            Some("  Description  "),
        )
        .expect("creates");
        assert_eq!(created.manifest.summary.as_deref(), Some("Summary"));
        assert_eq!(created.manifest.description.as_deref(), Some("Description"));
    }

    #[test]
    fn list_summary_falls_back_to_the_description_first_line_and_truncates() {
        let mut manifest = manifest();
        assert_eq!(list_summary(&manifest), "-");

        manifest.description = Some("First line\nSecond line".to_owned());
        assert_eq!(list_summary(&manifest), "First line");

        manifest.summary = Some("  Stored summary  ".to_owned());
        assert_eq!(list_summary(&manifest), "Stored summary");

        manifest.summary = Some("a".repeat(60));
        assert_eq!(list_summary(&manifest), "a".repeat(60));

        manifest.summary = Some("a".repeat(61));
        let summary = list_summary(&manifest);
        assert_eq!(summary.chars().count(), 60);
        assert!(summary.ends_with("..."), "{summary}");

        manifest.summary = Some("one\u{2028}two".to_owned());
        assert_eq!(list_summary(&manifest), "one");

        manifest.summary = None;
        manifest.description = Some("one\u{2029}two".to_owned());
        assert_eq!(list_summary(&manifest), "one");
    }

    #[test]
    fn json_reports_summary_and_description_and_omits_them_when_unset() {
        let mut manifest = manifest();
        let unset = bay_view(
            Path::new("/home/woba/workbays/fix-retry"),
            OsStr::new("fix-retry"),
            &manifest,
        );
        let unset = serde_json::to_value(&unset).expect("renders");
        assert!(unset.get("summary").is_none());
        assert!(unset.get("description").is_none());

        manifest.summary = Some("Retry failed imports".to_owned());
        manifest.description = Some("Long prose".to_owned());
        let set = bay_view(
            Path::new("/home/woba/workbays/fix-retry"),
            OsStr::new("fix-retry"),
            &manifest,
        );
        let set = serde_json::to_value(&set).expect("renders");
        assert_eq!(set["summary"], serde_json::json!("Retry failed imports"));
        assert_eq!(set["description"], serde_json::json!("Long prose"));
    }
}
