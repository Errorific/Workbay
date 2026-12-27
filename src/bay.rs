//! Bays: their names, and finding, creating, and reporting them.
mod lifecycle;
mod listing;
mod prune;

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;

use crate::check;
use crate::error::Error;
use crate::manifest::{self, Manifest};

use lifecycle::require_bay;

pub(crate) use lifecycle::archived_path;
pub use lifecycle::{
    Archived, Restored, close, contains, create, create_generated, find_containing, find_named,
    restore, status,
};
pub use listing::{Listed, Listing, Location, list};
pub use prune::{PrunableBay, PrunePlan, Pruned, plan_prune, prune_cutoff};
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
mod tests;
