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
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn manifest() -> Manifest {
        Manifest::new("2026-11-16T05:12:34Z".parse().expect("timestamp"))
    }

    #[test]
    fn live_manifest_omits_the_archive_date() {
        let json = serde_json::to_string_pretty(&manifest()).expect("renders");

        assert_eq!(
            json,
            "{\n  \"version\": 1,\n  \"created_at\": \"2026-11-16T05:12:34Z\"\n}"
        );
    }

    #[test]
    fn archived_manifest_records_the_archive_date() {
        let mut archived = manifest();
        archived.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));

        let json = serde_json::to_string(&archived).expect("renders");

        assert!(
            json.contains("\"archived_at\":\"2026-11-20T01:02:03Z\""),
            "{json}"
        );
    }

    #[test]
    fn a_written_manifest_reads_back_unchanged() {
        let directory = TempDir::new().expect("temp dir");

        write(directory.path(), &manifest()).expect("writes");

        let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
        let read: Manifest = serde_json::from_str(&text).expect("parses");

        assert_eq!(read.version, VERSION);
        assert_eq!(
            read.created_at.to_string(),
            "2026-11-16T05:12:34Z".to_owned()
        );
        assert!(read.archived_at.is_none());
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn a_written_manifest_reads_back_through_the_reader() {
        let directory = TempDir::new().expect("temp dir");
        write(directory.path(), &manifest()).expect("writes");

        let parsed = read(directory.path()).expect("reads");

        assert_eq!(parsed.version, VERSION);
        assert_eq!(
            parsed.created_at.to_string(),
            "2026-11-16T05:12:34Z".to_owned()
        );
        assert!(parsed.archived_at.is_none());
    }

    #[test]
    fn reading_names_the_manifest_that_is_missing() {
        let directory = TempDir::new().expect("temp dir");

        let error = read(directory.path()).expect_err("fails");

        assert!(
            matches!(error, Error::ReadManifest { path, .. } if path == directory.path().join(FILE_NAME))
        );
    }

    #[test]
    fn reading_names_the_manifest_it_cannot_parse() {
        let directory = TempDir::new().expect("temp dir");
        fs::write(directory.path().join(FILE_NAME), "not json").expect("writes");

        let error = read(directory.path()).expect_err("fails");

        assert!(
            matches!(error, Error::ParseManifest { path, .. } if path == directory.path().join(FILE_NAME))
        );
    }

    #[test]
    fn a_manifest_this_binary_cannot_parse_names_its_later_version() {
        let directory = TempDir::new().expect("temp dir");
        fs::write(
            directory.path().join(FILE_NAME),
            "{\"version\": 2, \"started_at\": \"2026-11-16T05:12:34Z\"}",
        )
        .expect("writes");

        let error = read(directory.path()).expect_err("fails");

        assert!(
            matches!(error, Error::ManifestVersionAhead { version: 2, .. }),
            "a later manifest was reported as corrupt JSON"
        );
    }

    #[test]
    fn a_manifest_this_binary_cannot_parse_but_that_is_not_ahead_is_corrupt() {
        let directory = TempDir::new().expect("temp dir");
        fs::write(
            directory.path().join(FILE_NAME),
            format!("{{\"version\": {VERSION}}}"),
        )
        .expect("writes");

        let error = read(directory.path()).expect_err("fails");

        assert!(matches!(error, Error::ParseManifest { .. }));
    }

    #[test]
    fn writing_keeps_a_field_this_binary_does_not_know() {
        let directory = TempDir::new().expect("temp dir");
        fs::write(
            directory.path().join(FILE_NAME),
            format!(
                "{{\"version\": {VERSION}, \"created_at\": \"2026-11-16T05:12:34Z\", \"notes\": [\"handover\"]}}"
            ),
        )
        .expect("writes");

        let mut manifest = read(directory.path()).expect("reads");
        manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
        write(directory.path(), &manifest).expect("writes");

        let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
        let value: serde_json::Value = serde_json::from_str(&text).expect("parses");
        assert_eq!(value["notes"], serde_json::json!(["handover"]));
        assert_eq!(
            value["archived_at"],
            serde_json::json!("2026-11-20T01:02:03Z")
        );
    }

    #[test]
    fn reading_tolerates_a_field_this_binary_does_not_know() {
        let directory = TempDir::new().expect("temp dir");
        fs::write(
            directory.path().join(FILE_NAME),
            format!(
                "{{\"version\": {VERSION}, \"created_at\": \"2026-11-16T05:12:34Z\", \"notes\": []}}"
            ),
        )
        .expect("writes");

        let manifest = read(directory.path()).expect("reads");

        assert_eq!(manifest.version, VERSION);
    }

    #[test]
    fn writing_replaces_the_manifest_without_leaving_a_temporary_file() {
        let directory = TempDir::new().expect("temp dir");

        write(directory.path(), &manifest()).expect("writes");
        let mut archived = manifest();
        archived.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
        write(directory.path(), &archived).expect("replaces");

        let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
        assert!(
            text.contains("\"archived_at\": \"2026-11-20T01:02:03Z\""),
            "{text}"
        );
        assert!(!directory.path().join(TEMP_FILE_NAME).exists());
    }

    #[test]
    fn writing_names_the_manifest_it_could_not_write() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("missing");

        let error = write(&bay, &manifest()).expect_err("fails");

        assert!(matches!(error, Error::WriteManifest { path, .. } if path == bay.join(FILE_NAME)));
    }

    #[test]
    fn summary_is_trimmed_and_validated() {
        assert_eq!(
            validate_summary("  Retry failed imports  ").expect("valid"),
            "Retry failed imports"
        );

        let longest = "é".repeat(SUMMARY_MAX_CHARS);
        assert_eq!(validate_summary(&longest).expect("valid"), longest);

        let too_long = "a".repeat(SUMMARY_MAX_CHARS + 1);
        assert!(matches!(
            validate_summary(&too_long),
            Err(Error::SummaryTooLong { chars, limit })
                if chars == SUMMARY_MAX_CHARS + 1 && limit == SUMMARY_MAX_CHARS
        ));
        assert!(matches!(validate_summary("   "), Err(Error::SummaryEmpty)));
        for value in [
            "one\ntwo",
            "one\rtwo",
            "one\ttwo",
            "one\u{7}two",
            "one\u{2028}two",
            "one\u{2029}two",
        ] {
            assert!(
                matches!(validate_summary(value), Err(Error::SummaryControlCharacter)),
                "accepted {value:?}"
            );
        }
    }

    #[test]
    fn description_is_trimmed_and_keeps_newlines_and_tabs() {
        assert_eq!(
            validate_description("  first line\n\tsecond line  ").expect("valid"),
            "first line\n\tsecond line"
        );
        assert!(matches!(
            validate_description("  \n\t "),
            Err(Error::DescriptionEmpty)
        ));
        for value in ["bad\u{7}", "bad\rcarriage"] {
            assert!(
                matches!(
                    validate_description(value),
                    Err(Error::DescriptionControlCharacter)
                ),
                "accepted {value:?}"
            );
        }
    }

    #[test]
    fn manifest_fields_are_optional_and_round_trip() {
        let mut with_fields = manifest();
        with_fields.summary = Some("Retry failed imports".to_owned());
        with_fields.description = Some("First line\nSecond line".to_owned());
        let json = serde_json::to_string(&with_fields).expect("renders");
        assert!(
            json.contains("\"summary\":\"Retry failed imports\""),
            "{json}"
        );
        assert!(
            json.contains("\"description\":\"First line\\nSecond line\""),
            "{json}"
        );

        let directory = TempDir::new().expect("temp dir");
        write(directory.path(), &with_fields).expect("writes");
        let parsed = read(directory.path()).expect("reads");
        assert_eq!(parsed.summary.as_deref(), Some("Retry failed imports"));
        assert_eq!(
            parsed.description.as_deref(),
            Some("First line\nSecond line")
        );
    }

    #[test]
    fn content_warnings_report_invalid_stored_values() {
        let bay = Path::new("/home/woba/workbays/fix-retry");
        let mut manifest = manifest();
        manifest.summary = Some("bad\nsummary".to_owned());
        manifest.description = Some("  ".to_owned());

        let warnings = content_warnings(bay, &manifest);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("summary contains a control character")),
            "{warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("description is empty")),
            "{warnings:?}"
        );

        manifest.summary = Some("one\u{2028}two".to_owned());
        manifest.description = Some("bad\u{7}".to_owned());
        let warnings = content_warnings(bay, &manifest);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("summary contains a control character")),
            "{warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("other than a newline or tab")),
            "{warnings:?}"
        );

        manifest.summary = Some("a".repeat(SUMMARY_MAX_CHARS + 1));
        manifest.description = Some("line\n".to_owned());
        let warnings = content_warnings(bay, &manifest);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("the limit is 180")),
            "{warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("description has surrounding whitespace")),
            "{warnings:?}"
        );

        manifest.summary = Some(format!("  {}  ", "a".repeat(SUMMARY_MAX_CHARS)));
        manifest.description = Some("  line  ".to_owned());
        let warnings = content_warnings(bay, &manifest);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("summary has surrounding whitespace")),
            "{warnings:?}"
        );
        assert!(
            !warnings
                .iter()
                .any(|warning| warning.contains("the limit is")),
            "trimmed summary length was judged on the untrimmed value: {warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("description has surrounding whitespace")),
            "{warnings:?}"
        );
    }

    #[test]
    fn empty_stored_values_are_treated_as_unset() {
        let mut manifest = manifest();
        manifest.summary = Some("  ".to_owned());
        manifest.description = Some("".to_owned());

        assert!(stored_summary(&manifest).is_none());
        assert!(stored_description(&manifest).is_none());
    }

    #[test]
    fn stored_values_are_read_trimmed() {
        let mut manifest = manifest();
        manifest.summary = Some("  Stored summary  ".to_owned());
        manifest.description = Some("  First line\nSecond line  ".to_owned());

        assert_eq!(stored_summary(&manifest), Some("Stored summary"));
        assert_eq!(
            stored_description(&manifest),
            Some("First line\nSecond line")
        );
    }

    #[test]
    fn lock_file_is_created_and_left_in_place() {
        let directory = TempDir::new().expect("temp dir");
        let lock_path = directory.path().join(LOCK_FILE_NAME);

        let lock = Lock::acquire(directory.path()).expect("locks");
        assert!(lock_path.is_file(), "the lock file was not created");
        drop(lock);
        assert!(lock_path.is_file(), "the lock file was removed");
        Lock::acquire(directory.path()).expect("locks again");
    }

    #[test]
    fn lock_contention_times_out_and_release_allows_retry() {
        let directory = TempDir::new().expect("temp dir");
        let held = Lock::acquire(directory.path()).expect("locks");

        let error = Lock::acquire_with(
            directory.path(),
            Duration::from_millis(30),
            Duration::from_millis(5),
        )
        .expect_err("must not acquire a held lock");

        assert!(
            matches!(error, Error::LockTimeout { ref path } if *path == directory.path().join(LOCK_FILE_NAME)),
            "unexpected error: {error:?}"
        );

        drop(held);
        Lock::acquire_with(
            directory.path(),
            Duration::from_millis(100),
            Duration::from_millis(5),
        )
        .expect("acquires after release");
    }

    #[test]
    fn locking_a_missing_bay_reports_a_changed_path() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("missing");

        let error = Lock::acquire_with(&bay, Duration::from_millis(50), Duration::from_millis(5))
            .expect_err("must not lock a missing bay");

        assert!(
            matches!(error, Error::LockPathChanged { ref path } if *path == bay),
            "unexpected error: {error:?}"
        );
    }

    #[test]
    fn waiter_fails_when_the_bay_moves_before_the_lock_is_released() {
        let directory = TempDir::new().expect("temp dir");
        let bay = directory.path().join("bay");
        fs::create_dir(&bay).expect("creates bay");
        let moved = directory.path().join("moved");
        let held = Lock::acquire(&bay).expect("locks");

        let waiter_bay = bay.clone();
        let waiter = thread::spawn(move || {
            Lock::acquire_with(
                &waiter_bay,
                Duration::from_secs(2),
                Duration::from_millis(5),
            )
        });
        thread::sleep(Duration::from_millis(30));
        fs::rename(&bay, &moved).expect("moves bay");
        drop(held);

        let error = waiter
            .join()
            .expect("waiter does not panic")
            .expect_err("waiter must not enter the moved bay");
        assert!(
            matches!(error, Error::LockPathChanged { ref path } if *path == bay),
            "unexpected error: {error:?}"
        );
    }
}
