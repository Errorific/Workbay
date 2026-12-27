use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use jiff::Timestamp;
use petname::Petnames;
use serde::Serialize;

use crate::agent;
use crate::check;
use crate::error::Error;
use crate::manifest::{self, Manifest};

use super::{
    ARCHIVE_DIRECTORY, ArchiveName, BayView, Created, GENERATED_WORD_COUNT,
    GENERATED_WORD_MAX_LENGTH, GENERATED_WORD_MIN_LENGTH, MAX_GENERATED_ATTEMPTS, Slug, Status,
    abbreviate_home, archive_stamp, bay_at, bay_name, bay_view, now_to_the_second, to_json,
};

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

pub(super) fn create_generated_with(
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
pub(super) fn generated_slug(name: &str) -> Result<Slug, Error> {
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
pub(super) fn is_generated_word(word: &str) -> bool {
    (GENERATED_WORD_MIN_LENGTH..=GENERATED_WORD_MAX_LENGTH).contains(&word.len())
        && word.bytes().all(|byte| byte.is_ascii_lowercase())
}

/// The word lists a generated bay name draws from.
pub(super) fn generated_petnames() -> Result<Petnames<'static>, Error> {
    let mut petnames = Petnames::small();
    petnames.retain(is_generated_word);
    require_usable_generated_words(&petnames)?;
    Ok(petnames)
}

/// Refuses word lists that cannot supply a word for every generated position.
pub(super) fn require_usable_generated_words(petnames: &Petnames<'_>) -> Result<(), Error> {
    let empty = [&petnames.adverbs, &petnames.adjectives, &petnames.nouns]
        .into_iter()
        .any(|list| list.is_empty());
    if empty {
        Err(Error::GeneratedSlugUnavailable)
    } else {
        Ok(())
    }
}

pub(super) fn create_with(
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
pub(super) fn close_at(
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
pub(super) fn close_from_status(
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

/// Confirms that a directory is a bay and returns its path.
///
/// A bay is a real directory in the root holding a manifest that is a real
/// file. Symbolic links are refused rather than followed: a bay is archived by
/// renaming it, so archiving a link would move the link and leave the bay's
/// contents where they are.
pub(super) fn require_bay(path: PathBuf) -> Result<PathBuf, Error> {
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
