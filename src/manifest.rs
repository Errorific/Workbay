//! The manifest that marks a directory as a bay.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::Error;

/// File name of the manifest in a bay's root.
pub const FILE_NAME: &str = "workbay.json";

/// Temporary file used while the manifest is being replaced.
const TEMP_FILE_NAME: &str = ".workbay.json.tmp";

/// Version of the manifest format written by this binary.
pub const VERSION: u32 = 1;

/// Longest summary accepted, in Unicode characters.
pub const SUMMARY_MAX_CHARS: usize = 180;

/// Sidecar file whose lock serialises manifest mutations in a bay.
pub const LOCK_FILE_NAME: &str = ".workbay.lock";

/// How long a command waits for a bay's manifest lock.
const LOCK_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a command sleeps between attempts to take the lock.
const LOCK_RETRY: Duration = Duration::from_millis(25);

/// The record that identifies a bay and its dates.
///
/// Only facts that cannot be derived from the bay's contents are stored. The
/// bay's name is the name of its directory, and the projects a bay holds and
/// everything the safety check reports are read from the disk when they are
/// needed, so there is one answer to each question.
#[derive(Debug, Deserialize, Serialize)]
pub struct Manifest {
    /// Version of the manifest format.
    pub version: u32,
    /// When the bay was created.
    pub created_at: Timestamp,
    /// Short, single-line description. Absent when the bay has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Longer free-form description. Absent when the bay has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// When the bay was archived. Absent while the bay is live, except after a
    /// failed `bay close`, until the bay is closed again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<Timestamp>,
    /// Fields this binary does not know, kept as they were read.
    ///
    /// A command that rewrites the manifest, such as `bay close`, would
    /// otherwise delete whatever a later version of bay recorded there.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, serde_json::Value>,
}

impl Manifest {
    /// Records the identity of a bay that was just created.
    pub fn new(created_at: Timestamp) -> Self {
        Self {
            version: VERSION,
            created_at,
            summary: None,
            description: None,
            archived_at: None,
            unknown: BTreeMap::new(),
        }
    }
}

/// Validates and normalises a summary for storing.
///
/// Surrounding whitespace is trimmed. The stored value is single-line, free of
/// control characters, and at most [`SUMMARY_MAX_CHARS`] Unicode characters.
pub fn validate_summary(value: &str) -> Result<String, Error> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(Error::SummaryEmpty);
    }
    if trimmed.chars().any(is_forbidden_in_summary) {
        return Err(Error::SummaryControlCharacter);
    }
    let chars = trimmed.chars().count();
    if chars > SUMMARY_MAX_CHARS {
        return Err(Error::SummaryTooLong {
            chars,
            limit: SUMMARY_MAX_CHARS,
        });
    }
    Ok(trimmed.to_owned())
}

/// Whether a character is a control character or a Unicode line separator.
fn is_forbidden_in_summary(value: char) -> bool {
    value.is_control() || matches!(value, '\u{2028}' | '\u{2029}')
}

/// Whether a character breaks a line in Unicode text.
pub(crate) fn is_line_break(value: char) -> bool {
    matches!(
        value,
        '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

/// Validates and normalises a description for storing.
///
/// Surrounding whitespace is trimmed. Newlines and tabs are kept; other
/// control characters are rejected.
pub fn validate_description(value: &str) -> Result<String, Error> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(Error::DescriptionEmpty);
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(Error::DescriptionControlCharacter);
    }
    Ok(trimmed.to_owned())
}

/// The stored summary when it is usable as a value.
///
/// An empty or whitespace-only value is treated as unset; the manifest
/// warnings report it as invalid.
pub fn stored_summary(manifest: &Manifest) -> Option<&str> {
    manifest
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The stored description when it is usable as a value.
pub fn stored_description(manifest: &Manifest) -> Option<&str> {
    manifest
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Warnings about stored summary or description values that violate the
/// manifest contract.
///
/// The manifest remains readable and the bay remains usable. Callers print
/// these on stderr so JSON output stays parseable.
pub fn content_warnings(bay: &Path, manifest: &Manifest) -> Vec<String> {
    let path = bay.join(FILE_NAME);
    let mut warnings = Vec::new();

    if let Some(summary) = &manifest.summary
        && let Some(problem) = stored_summary_problem(summary)
    {
        warnings.push(format!("{}: {problem}", path.display()));
    }
    if let Some(description) = &manifest.description
        && let Some(problem) = stored_description_problem(description)
    {
        warnings.push(format!("{}: {problem}", path.display()));
    }

    warnings
}

fn stored_summary_problem(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some("summary is empty; omit the field to leave it unset".to_owned());
    }
    if value.chars().any(is_forbidden_in_summary) {
        return Some("summary contains a control character".to_owned());
    }
    if value != trimmed {
        return Some("summary has surrounding whitespace; stored values are trimmed".to_owned());
    }
    let chars = trimmed.chars().count();
    if chars > SUMMARY_MAX_CHARS {
        return Some(format!(
            "summary is {chars} characters; the limit is {SUMMARY_MAX_CHARS}"
        ));
    }
    None
}

fn stored_description_problem(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some("description is empty; omit the field to leave it unset".to_owned());
    }
    if value
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Some(
            "description contains a control character other than a newline or tab".to_owned(),
        );
    }
    if value != trimmed {
        return Some(
            "description has surrounding whitespace; stored values are trimmed".to_owned(),
        );
    }
    None
}

/// A held exclusive lock on a bay's manifest mutation sidecar.
///
/// The sidecar is never replaced or unlinked, so its inode stays the same for
/// the bay's lifetime and every writer coordinates on the same lock. The
/// kernel releases the lock when the file is closed or the process exits.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DirectoryId {
    dev: u64,
    ino: u64,
}

fn directory_id(path: &Path) -> io::Result<DirectoryId> {
    let metadata = fs::metadata(path)?;
    Ok(DirectoryId {
        dev: metadata.dev(),
        ino: metadata.ino(),
    })
}

fn lock_directory_id(bay: &Path) -> Result<DirectoryId, Error> {
    directory_id(bay).map_err(|source| match source.kind() {
        io::ErrorKind::NotFound => Error::LockPathChanged {
            path: bay.to_path_buf(),
        },
        _ => Error::LockBay {
            path: bay.to_path_buf(),
            source,
        },
    })
}

/// Confirms `bay` is still the directory the lock was opened for.
fn verify_lock_directory(bay: &Path, identity: DirectoryId) -> Result<(), Error> {
    if lock_directory_id(bay)? == identity {
        return Ok(());
    }
    Err(Error::LockPathChanged {
        path: bay.to_path_buf(),
    })
}

/// Waits before the next lock attempt, failing once the deadline passes.
fn wait_for_retry(lock_path: &Path, deadline: Instant, retry: Duration) -> Result<(), Error> {
    let now = Instant::now();
    if now >= deadline {
        return Err(Error::LockTimeout {
            path: lock_path.to_path_buf(),
        });
    }
    thread::sleep(retry.min(deadline.duration_since(now)));
    Ok(())
}

impl Lock {
    /// Locks `bay`'s manifest sidecar, creating it if needed.
    pub fn acquire(bay: &Path) -> Result<Self, Error> {
        Self::acquire_with(bay, LOCK_TIMEOUT, LOCK_RETRY)
    }

    fn acquire_with(bay: &Path, timeout: Duration, retry: Duration) -> Result<Self, Error> {
        let identity = lock_directory_id(bay)?;
        let lock_path = bay.join(LOCK_FILE_NAME);
        let deadline = Instant::now() + timeout;

        loop {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock_path)
                .map_err(|source| match source.kind() {
                    io::ErrorKind::NotFound => Error::LockPathChanged {
                        path: bay.to_path_buf(),
                    },
                    _ => Error::LockBay {
                        path: lock_path.clone(),
                        source,
                    },
                })?;

            match file.try_lock() {
                Ok(()) => {
                    verify_lock_directory(bay, identity)?;
                    return Ok(Self { _file: file });
                }
                Err(TryLockError::WouldBlock) => {
                    wait_for_retry(&lock_path, deadline, retry)?;
                }
                Err(TryLockError::Error(source)) => {
                    return Err(Error::LockBay {
                        path: lock_path,
                        source,
                    });
                }
            }
        }
    }
}

/// Reads and parses a bay's manifest.
///
/// A missing manifest is reported as a read failure like any other. Callers
/// that need to tell a directory that is not a bay from a bay whose manifest
/// cannot be read check for the file before calling this.
///
/// A manifest whose shape this binary can read is read whatever version it
/// records, so a field added by a later version does not make an older bay
/// unusable. One whose shape it cannot read is reported against its version
/// when it names a version ahead of this binary, rather than as plain corrupt
/// JSON, because the two need different fixes.
pub fn read(bay: &Path) -> Result<Manifest, Error> {
    let path = bay.join(FILE_NAME);
    let text = fs::read_to_string(&path).map_err(|source| Error::ReadManifest {
        path: path.clone(),
        source,
    })?;

    serde_json::from_str(&text).map_err(|source| match version_in(&text) {
        Some(version) if version > VERSION => Error::ManifestVersionAhead { path, version },
        _ => Error::ParseManifest { path, source },
    })
}

/// A warning when a manifest records a version this binary does not write.
///
/// The warning names the manifest path, because a caller may be reporting a
/// bay that is not the one being operated on.
pub fn version_warning(bay: &Path, manifest: &Manifest) -> Option<String> {
    if manifest.version == VERSION {
        None
    } else {
        Some(format!(
            "{} was written as manifest version {}; this version of bay understands version {}",
            bay.join(FILE_NAME).display(),
            manifest.version,
            VERSION
        ))
    }
}

/// The version a manifest records, if its text records one at all.
fn version_in(text: &str) -> Option<u32> {
    /// The one field worth reading from a manifest that does not otherwise
    /// parse.
    #[derive(Deserialize)]
    struct VersionOnly {
        version: u32,
    }

    serde_json::from_str::<VersionOnly>(text)
        .ok()
        .map(|probe| probe.version)
}

/// Writes the manifest, replacing any existing one.
///
/// The manifest is written to a temporary file in the bay and renamed into
/// place, so an interrupted write cannot leave a truncated manifest behind.
pub fn write(bay: &Path, manifest: &Manifest) -> Result<(), Error> {
    let path = bay.join(FILE_NAME);
    let temp = bay.join(TEMP_FILE_NAME);
    let mut text = serde_json::to_string_pretty(manifest)?;
    text.push('\n');

    let result = write_replacing(bay, &temp, &path, &text);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn write_replacing(bay: &Path, temp: &Path, path: &Path, text: &str) -> Result<(), Error> {
    let write_error = |source| Error::WriteManifest {
        path: path.to_path_buf(),
        source,
    };

    let mut file = File::create(temp).map_err(write_error)?;
    file.write_all(text.as_bytes()).map_err(write_error)?;
    file.sync_all().map_err(write_error)?;
    drop(file);
    fs::rename(temp, path).map_err(write_error)?;

    // A rename is only durable once the directory holding it is synced.
    File::open(bay)
        .and_then(|directory| directory.sync_all())
        .map_err(write_error)
}

#[cfg(test)]
mod tests;
