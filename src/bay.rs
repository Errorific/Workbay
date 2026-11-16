//! Bays: their names, and creating one.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Serialize;

use crate::error::Error;
use crate::manifest::{self, Manifest};

/// Longest bay name accepted, in characters.
pub const MAX_SLUG_LENGTH: usize = 64;

/// A bay's name, valid as a single directory name.
///
/// Names are limited to lowercase letters, digits, and hyphens because they
/// become directory and archive names, and because a case-insensitive
/// filesystem would otherwise let two bays collide.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Slug(String);

impl Slug {
    /// Validates a name given on the command line.
    pub fn parse(value: &str) -> Result<Self, Error> {
        let valid = !value.is_empty()
            && value.chars().count() <= MAX_SLUG_LENGTH
            && value.chars().next().is_some_and(is_letter_or_digit)
            && value.chars().next_back().is_some_and(is_letter_or_digit)
            && value.chars().all(|c| is_letter_or_digit(c) || c == '-');

        if valid {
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

/// A bay that was created.
#[derive(Debug)]
pub struct Created {
    /// The bay's directory.
    pub path: PathBuf,
    /// The manifest written to it.
    pub manifest: Manifest,
}

impl Created {
    /// Renders the created bay for a person, abbreviating a path below `home`.
    pub fn describe(&self, home: Option<OsString>) -> String {
        format!(
            "✓ Created bay {} at {}",
            self.manifest.slug,
            abbreviate_home(&self.path, home)
        )
    }

    /// Renders the created bay as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            path: String,
            version: u32,
            slug: &'a str,
            created_at: Timestamp,
        }

        let view = View {
            path: self.path.to_string_lossy().into_owned(),
            version: self.manifest.version,
            slug: &self.manifest.slug,
            created_at: self.manifest.created_at,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }
}

/// Creates the bay's directory and writes its manifest.
///
/// The directory is created exclusively, so an existing path of any kind is an
/// error rather than something to write into. If the manifest cannot be
/// written the directory is removed again, so a failed attempt does not block
/// the next one.
pub fn create(root: &Path, slug: &Slug) -> Result<Created, Error> {
    create_with(root, slug, manifest::write)
}

fn create_with(
    root: &Path,
    slug: &Slug,
    write_manifest: impl FnOnce(&Path, &Manifest) -> Result<(), Error>,
) -> Result<Created, Error> {
    // Read the clock before creating anything, so a broken system clock cannot
    // leave a directory without a manifest behind.
    let manifest = Manifest::new(slug.as_str().to_owned(), now_to_the_second());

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

    if let Err(error) = write_manifest(&path, &manifest) {
        // The directory was created exclusively for this bay moments ago, so
        // everything in it was written by this attempt. Removing it leaves no
        // half-bay that would block a retry.
        let _ = fs::remove_dir_all(&path);
        return Err(error);
    }

    Ok(Created { path, manifest })
}

/// A lowercase ASCII letter or a digit, the only characters a slug may
/// start or end with.
fn is_letter_or_digit(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit()
}

/// The current time, truncated to the second.
fn now_to_the_second() -> Timestamp {
    let now = Timestamp::now();
    Timestamp::from_second(now.as_second()).expect("the seconds of a valid timestamp are in range")
}

/// Renders a path with a leading home directory replaced by `~`.
fn abbreviate_home(path: &Path, home: Option<OsString>) -> String {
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

        let created = create(&root, &slug("fix-retry")).expect("creates");

        assert_eq!(created.path, root.join("fix-retry"));
        assert!(created.path.is_dir());
        let text = fs::read_to_string(created.path.join(manifest::FILE_NAME)).expect("reads");
        let read: Manifest = serde_json::from_str(&text).expect("parses");
        assert_eq!(read.version, manifest::VERSION);
        assert_eq!(read.slug, "fix-retry");
        assert!(read.archived_at.is_none());
    }

    #[test]
    fn refuses_an_existing_bay() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        let existing = root.join("fix-retry");
        fs::create_dir_all(&existing).expect("creates directory");
        fs::write(existing.join("notes.md"), "work in progress").expect("writes file");

        let error = create(&root, &slug("fix-retry")).expect_err("refuses");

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

        let error = create(&root, &slug("fix-retry")).expect_err("refuses");

        assert!(matches!(error, Error::BayExists { .. }));
    }

    #[test]
    fn reports_a_root_that_cannot_be_created() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("workbays");
        fs::write(&root, "not a directory").expect("writes file");

        let error = create(&root, &slug("fix-retry")).expect_err("fails");

        assert!(matches!(error, Error::CreateWorkbaysRoot { path, .. } if path == root));
    }

    #[test]
    fn describes_the_created_bay_with_an_absolute_path() {
        let directory = TempDir::new().expect("temp dir");
        let created = create(directory.path(), &slug("fix-retry")).expect("creates");

        assert_eq!(
            created.describe(Some(OsString::from("/home/woba"))),
            format!("✓ Created bay fix-retry at {}", created.path.display())
        );
    }

    #[test]
    fn describes_the_created_bay_with_an_abbreviated_path() {
        let created = Created {
            path: PathBuf::from("/home/woba/workbays/fix-retry"),
            manifest: Manifest::new(
                "fix-retry".to_owned(),
                "2026-11-16T05:12:34Z".parse().expect("timestamp"),
            ),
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

        let error = create_with(&root, &slug("fix-retry"), |bay, _| {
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
    fn json_names_the_bay_and_its_manifest_fields() {
        let directory = TempDir::new().expect("temp dir");
        let created = create(directory.path(), &slug("fix-retry")).expect("creates");

        let value: serde_json::Value =
            serde_json::from_str(&created.to_json().expect("renders")).expect("parses");

        assert_eq!(value["path"], serde_json::json!(created.path));
        assert_eq!(value["version"], serde_json::json!(manifest::VERSION));
        assert_eq!(value["slug"], serde_json::json!("fix-retry"));
        assert!(value["created_at"].is_string());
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
}
