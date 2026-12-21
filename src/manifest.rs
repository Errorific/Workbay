//! The manifest that marks a directory as a bay.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::Error;

/// File name of the manifest in a bay's root.
pub const FILE_NAME: &str = "workbay.json";

/// Temporary file used while the manifest is being replaced.
const TEMP_FILE_NAME: &str = ".workbay.json.tmp";

/// Version of the manifest format written by this binary.
pub const VERSION: u32 = 1;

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
            archived_at: None,
            unknown: BTreeMap::new(),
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
}
