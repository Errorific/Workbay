//! The manifest that marks a directory as a bay.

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
/// projects a bay holds and everything the safety check reports are read from
/// the disk when they are needed, so there is one answer to each question.
#[derive(Debug, Deserialize, Serialize)]
pub struct Manifest {
    /// Version of the manifest format.
    pub version: u32,
    /// The task's name. It need not match the directory name once archived.
    pub slug: String,
    /// When the bay was created.
    pub created_at: Timestamp,
    /// When the bay was archived. Absent while the bay is live.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<Timestamp>,
}

impl Manifest {
    /// Records the identity of a bay that was just created.
    pub fn new(slug: String, created_at: Timestamp) -> Self {
        Self {
            version: VERSION,
            slug,
            created_at,
            archived_at: None,
        }
    }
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
        Manifest::new(
            "fix-retry".to_owned(),
            "2026-11-16T05:12:34Z".parse().expect("timestamp"),
        )
    }

    #[test]
    fn live_manifest_omits_the_archive_date() {
        let json = serde_json::to_string_pretty(&manifest()).expect("renders");

        assert_eq!(
            json,
            "{\n  \"version\": 1,\n  \"slug\": \"fix-retry\",\n  \"created_at\": \"2026-11-16T05:12:34Z\"\n}"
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
        assert_eq!(read.slug, "fix-retry");
        assert_eq!(
            read.created_at.to_string(),
            "2026-11-16T05:12:34Z".to_owned()
        );
        assert!(read.archived_at.is_none());
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn writing_replaces_the_manifest_without_leaving_a_temporary_file() {
        let directory = TempDir::new().expect("temp dir");

        write(directory.path(), &manifest()).expect("writes");
        let mut archived = manifest();
        archived.slug = "renamed".to_owned();
        write(directory.path(), &archived).expect("replaces");

        let text = fs::read_to_string(directory.path().join(FILE_NAME)).expect("reads");
        assert!(text.contains("\"slug\": \"renamed\""), "{text}");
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
