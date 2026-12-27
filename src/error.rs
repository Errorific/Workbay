//! Errors reported by `bay`.

use std::io;
use std::path::PathBuf;

use crate::bay::MAX_SLUG_LENGTH;
use crate::completion::NO_SHELL_REASON;
use crate::manifest::{FILE_NAME, VERSION};

/// A failure that `bay` reports to the user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Neither `XDG_CONFIG_HOME` nor `HOME` is set to an absolute path, so the
    /// configuration file has no predictable location.
    #[error("cannot locate the configuration file: set HOME or an absolute XDG_CONFIG_HOME")]
    NoConfigDirectory,

    /// The configuration file exists but could not be read.
    #[error("reading config file {}: {source}", path.display())]
    ReadConfig {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The configuration file was read but is not valid TOML.
    #[error("parsing config file {}: {source}", path.display())]
    ParseConfig {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    /// A path setting is empty.
    #[error("{setting} must not be empty")]
    SettingPathEmpty { setting: &'static str },

    /// A path setting is relative, so it would resolve against the working
    /// directory, which is a bay that a later command may archive.
    #[error("{setting} must be an absolute path: {}", path.display())]
    SettingPathNotAbsolute {
        setting: &'static str,
        path: PathBuf,
    },

    /// A path setting uses a `~user` form, which `bay` does not expand.
    #[error("{setting} supports a leading ~, not ~user: {}", path.display())]
    SettingPathUnsupportedTilde {
        setting: &'static str,
        path: PathBuf,
    },

    /// A setting that counts days is zero.
    #[error("{setting} must be a positive number of days")]
    SettingDaysNotPositive { setting: &'static str },

    /// A setting that counts projects, threads, or failures is zero.
    #[error("{setting} must be a positive integer")]
    SettingNotPositive { setting: &'static str },

    /// A path setting starts with `~` but the home directory cannot be
    /// resolved, so the path cannot be used.
    #[error("{setting} uses ~ but HOME is not set to an absolute path")]
    NoHomeForSetting { setting: &'static str },

    /// A list setting has an entry that names no path.
    #[error("{setting} entry {number} has no path; add path = \"...\" to it")]
    SettingPathMissing {
        setting: &'static str,
        number: usize,
    },

    /// Seeding the configuration would overwrite a file that is already there.
    #[error("config file {} already exists", path.display())]
    ConfigExists { path: PathBuf },

    /// The configuration file could not be created or written.
    #[error("writing config file {}: {source}", path.display())]
    WriteConfig {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Updating the configuration needs an existing file to read.
    #[error("config file {} does not exist; run bay config init first", path.display())]
    ConfigMissing { path: PathBuf },

    /// Updating the configuration would write through a symbolic link.
    #[error(
        "config file {} is a symbolic link; bay config update will not replace it",
        path.display()
    )]
    ConfigIsSymbolicLink { path: PathBuf },

    /// The directory an updated configuration was asked to write into is
    /// missing.
    #[error(
        "config directory {} does not exist; create it before writing the configuration",
        path.display()
    )]
    ConfigDirectoryMissing { path: PathBuf },

    /// The updated configuration could not be rendered as TOML.
    #[error("rendering updated config: {source}")]
    RenderConfig {
        #[source]
        source: toml::ser::Error,
    },

    /// The rendered configuration failed to parse back as TOML.
    #[error("rendered config is not valid TOML: {source}")]
    RenderedConfigInvalid {
        #[source]
        source: toml::de::Error,
    },

    /// The config file was replaced, but syncing its directory failed.
    #[error(
        "config file {} was written, but syncing directory {}: {source}",
        path.display(),
        directory.display()
    )]
    SyncConfigDirectory {
        path: PathBuf,
        directory: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A slug cannot be used as a bay directory name.
    #[error(
        "invalid slug \"{slug}\": use lowercase letters, digits and hyphens, starting and ending with a letter or digit, at most {MAX_SLUG_LENGTH} characters"
    )]
    InvalidSlug { slug: String },

    /// A bay already occupies the path, or something else does.
    #[error("cannot create a bay at {}: already exists", path.display())]
    BayExists { path: PathBuf },

    /// Every generated name collided with an existing path.
    #[error("could not generate an unused slug after {attempts} attempts")]
    SlugGenerationExhausted { attempts: usize },

    /// The word lists produced no usable name to generate a slug from.
    #[error("cannot generate a bay name: the word lists produced no usable name")]
    GeneratedSlugUnavailable,

    /// A summary has no text after trimming.
    #[error("summary must not be empty")]
    SummaryEmpty,

    /// A summary contains a control character.
    #[error("summary contains a control character; use a single line without tabs or line breaks")]
    SummaryControlCharacter,

    /// A summary exceeds the allowed length.
    #[error("summary is {chars} characters; the limit is {limit} characters")]
    SummaryTooLong { chars: usize, limit: usize },

    /// A description has no text after trimming.
    #[error("description must not be empty")]
    DescriptionEmpty,

    /// A description contains a control character other than a newline or tab.
    #[error("description contains a control character other than a newline or tab")]
    DescriptionControlCharacter,

    /// A getter was asked for a field the bay has not set.
    #[error("{field} is not set for bay {name}")]
    FieldNotSet { field: &'static str, name: String },

    /// A set command had no text and stdin was a terminal.
    #[error("no {field} given: pass text or pipe it on stdin")]
    MissingText { field: &'static str },

    /// Reading text from stdin failed.
    #[error("reading {field} from stdin: {source}")]
    ReadStandardInput {
        field: &'static str,
        #[source]
        source: io::Error,
    },

    /// A generated name does not have the shape bay generates.
    #[error(
        "cannot generate a bay name: {name:?} is not three distinct words of 3 to 7 lowercase letters"
    )]
    InvalidGeneratedSlug { name: String },

    /// The directory that holds bays could not be created.
    #[error("creating workbays directory {}: {source}", path.display())]
    CreateWorkbaysRoot {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay's directory could not be created.
    #[error("creating bay {}: {source}", path.display())]
    CreateBay {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay's manifest could not be written.
    #[error("writing manifest {}: {source}", path.display())]
    WriteManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay's manifest could not be read.
    #[error("reading manifest {}: {source}", path.display())]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A bay's mutation lock could not be opened or taken.
    #[error("locking {}: {source}", path.display())]
    LockBay {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A bay's mutation lock was not released within the wait limit.
    #[error("timed out waiting for bay lock {}", path.display())]
    LockTimeout { path: PathBuf },

    /// The bay path changed while waiting for its lock.
    #[error("bay at {} changed while waiting for its lock; retry the command", path.display())]
    LockPathChanged { path: PathBuf },

    /// A command that moves the shell was run with no shell listening for it,
    /// so no directory it named would be entered.
    #[error("no shell to move: {NO_SHELL_REASON}")]
    NoShellToMove,

    /// The directory a command asked the shell to change into could not be
    /// written for it.
    #[error("writing the shell directive {}: {source}", path.display())]
    WriteDirective {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A path a command must inspect cannot be inspected.
    #[error("reading {}: {source}", path.display())]
    ReadBay {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A symbolic link stands where a bay belongs.
    #[error(
        "no bay at {}: it is a symbolic link, and a bay is a real directory",
        path.display()
    )]
    BayIsSymbolicLink { path: PathBuf },

    /// The manifest was read but is not valid JSON.
    #[error("parsing manifest {}: {source}", path.display())]
    ParseManifest {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    /// The manifest records a version from a later bay than this one.
    #[error(
        "manifest {} is version {}, and this version of bay reads up to version {}",
        path.display(),
        version,
        VERSION
    )]
    ManifestVersionAhead { path: PathBuf, version: u32 },

    /// The manifest is there but cannot be read as a manifest.
    #[error("reading manifest {}: not a regular file", path.display())]
    ManifestNotAFile { path: PathBuf },

    /// A symbolic link stands where a manifest belongs.
    #[error(
        "reading manifest {}: it is a symbolic link, and a manifest is a real file",
        path.display()
    )]
    ManifestIsSymbolicLink { path: PathBuf },

    /// The agent instructions could not be written into a bay.
    #[error("writing agent instructions {}: {source}", path.display())]
    WriteAgentInstructions {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A skill could not be written to a skill store.
    #[error("writing skill {}: {source}", path.display())]
    WriteSkill {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A skill in a skill store could not be removed.
    #[error("removing skill {}: {source}", path.display())]
    RemoveSkill {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The installed stub is an older revision than the bundled one, so
    /// installing is refused.
    #[error(
        "the {name} skill at {} is revision {installed}, older than the bundled revision {bundled}; run bay skills update --dir {} to refresh it",
        path.display(),
        directory.display()
    )]
    SkillOlder {
        path: PathBuf,
        directory: PathBuf,
        name: &'static str,
        installed: u64,
        bundled: u64,
    },

    /// The installed skill file is not something bay can account for.
    #[error(
        "{}: {reason}; run bay skills install --dir {} --force to replace it",
        path.display(),
        directory.display()
    )]
    SkillUnexpected {
        path: PathBuf,
        directory: PathBuf,
        reason: String,
    },

    /// The installed skill file is not something bay can account for, so
    /// removing it is refused.
    #[error(
        "{}: {reason}; run bay skills remove --dir {} --force to remove it",
        path.display(),
        directory.display()
    )]
    SkillUnexpectedNotRemoved {
        path: PathBuf,
        directory: PathBuf,
        reason: String,
    },

    /// The installed stub is a newer revision than the bundled one.
    #[error(
        "refusing to downgrade the {name} skill at {} from revision {installed} to revision {bundled}: it was installed by a newer version of bay; run bay skills update --dir {} --force to downgrade it",
        path.display(),
        directory.display()
    )]
    SkillDowngrade {
        path: PathBuf,
        directory: PathBuf,
        name: &'static str,
        installed: u64,
        bundled: u64,
    },

    /// The installed stub is a newer revision than the bundled one, so removing
    /// it is refused.
    #[error(
        "refusing to remove the {name} skill at {}: revision {installed} is newer than the bundled revision {bundled}; run bay skills remove --dir {} --force to remove it",
        path.display(),
        directory.display()
    )]
    SkillNewerNotRemoved {
        path: PathBuf,
        directory: PathBuf,
        name: &'static str,
        installed: u64,
        bundled: u64,
    },

    /// A skill name given to `bay skills get` is not bundled.
    #[error("unknown skill \"{name}\"; run bay skills list to see the bundled skills")]
    UnknownSkill { name: String },

    /// No bay exists at the path a command was pointed at.
    #[error("no bay at {}", path.display())]
    BayNotFound { path: PathBuf },

    /// A directory is there, but nothing in it marks it as a bay.
    #[error(
        "no bay at {}: the directory has no {} manifest",
        path.display(),
        FILE_NAME
    )]
    NotABay { path: PathBuf },

    /// The safety check found work that closing the bay would discard.
    #[error(
        "refusing to close bay {}: {}; use --force to archive it anyway",
        path.display(),
        findings
    )]
    BayNotSafeToClose { path: PathBuf, findings: String },

    /// A command was pointed inside the archive, whose bays are not targets.
    #[error(
        "no bay at {}: it is the archive, and an archived bay is not a target",
        path.display()
    )]
    ArchiveIsNotABay { path: PathBuf },

    /// Something already occupies the path a bay would be archived to.
    #[error("cannot archive to {}: it already exists", path.display())]
    ArchiveOccupied { path: PathBuf },

    /// The path a bay would be archived to could not be inspected.
    #[error("checking the archive destination {}: {source}", path.display())]
    ReadArchiveDestination {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The directory that holds archived bays could not be created.
    #[error("creating archive directory {}: {source}", path.display())]
    CreateArchive {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay could not be moved into the archive.
    #[error("moving bay {} to {}: {source}", from.display(), to.display())]
    ArchiveBay {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The name of an archived bay's directory cannot be used as one.
    #[error(
        "invalid archived bay name \"{name}\": use the name of a directory in the archive, such as 20261117T221412Z-fix-retry"
    )]
    InvalidArchiveName { name: String },

    /// Something already occupies the path a bay would be restored to.
    #[error("cannot restore to {}: it already exists", path.display())]
    RestoreOccupied { path: PathBuf },

    /// The path a bay would be restored to could not be inspected.
    #[error("checking the restore destination {}: {source}", path.display())]
    ReadRestoreDestination {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The bay could not be moved out of the archive.
    #[error("restoring bay {} to {}: {source}", from.display(), to.display())]
    RestoreBay {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
    },

    /// An archived bay could not be removed during a prune.
    #[error(
        "removing archived bay {}: {source}; removed before the failure: {removed}",
        path.display()
    )]
    RemoveArchivedBay {
        path: PathBuf,
        removed: String,
        #[source]
        source: io::Error,
    },

    /// The directory that holds bays is not there, so no bay can be named.
    #[error(
        "no bay at {}: workbays root {} is not a directory",
        path.display(),
        root.display()
    )]
    WorkbaysRootNotDirectory { path: PathBuf, root: PathBuf },

    /// The working directory could not be read, so there is no bay to act on.
    #[error("reading the working directory: {source}")]
    WorkingDirectory {
        #[source]
        source: io::Error,
    },

    /// The working directory is not below the workbays root, so no bay holds
    /// it.
    #[error(
        "no bay contains {}: bays live directly in {}",
        from.display(),
        root.display()
    )]
    NotInsideBay { from: PathBuf, root: PathBuf },

    /// A repository URL bay cannot clone from.
    #[error(
        "invalid repository URL \"{url}\": use an https:// or ssh:// URL, or the user@host:path form"
    )]
    InvalidRepoUrl { url: String },

    /// The repository name as it appears in the URL cannot be used as a
    /// directory name.
    #[error(
        "cannot add a project from \"{url}\": the repository name \"{name}\" cannot be used as a directory name"
    )]
    UnsupportedRepoName { url: String, name: String },

    /// Something already occupies the directory a project would be cloned
    /// into.
    #[error(
        "cannot add a project to {}: it already exists; if an earlier add was interrupted, remove the leftover and retry",
        path.display()
    )]
    ProjectExists { path: PathBuf },

    /// The directory for a project could not be created.
    #[error("creating project directory {}: {source}", path.display())]
    CreateProjectDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Cloning a project failed.
    #[error("cloning {url} into {}: {reason}", path.display())]
    CloneProject {
        url: String,
        path: PathBuf,
        reason: String,
    },

    /// A failed clone left a directory that could not be removed.
    #[error(
        "cloning into {} failed ({reason}), and the partial clone could not be removed: {source}",
        path.display()
    )]
    CleanFailedClone {
        path: PathBuf,
        reason: String,
        #[source]
        source: io::Error,
    },

    /// A project name cannot be used as a directory name.
    #[error(
        "invalid project name \"{name}\": use the name of a directory in a project library, not a path or a URL"
    )]
    InvalidProjectName { name: String },

    /// No configured library holds a project by that name.
    #[error("no project named \"{name}\" in any project library: searched {searched}")]
    ProjectNotFound { name: String, searched: String },

    /// A project name was given but no library is configured to look in.
    #[error(
        "no project named \"{name}\": no project libraries are configured; add a [[project_library]] entry to {path}"
    )]
    ProjectLibraryEmpty { name: String, path: PathBuf },

    /// A configured project library exists but could not be read.
    #[error("reading project library {}: {source}", path.display())]
    ReadProjectLibrary {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// `--library` named a path that is not one of the configured project
    /// libraries.
    #[error("project library {} is not configured", path.display())]
    ProjectLibraryNotConfigured { path: PathBuf },

    /// One or more projects failed while updating the project libraries.
    #[error("update failed for {failed} of {total} projects")]
    ProjectUpdateFailed { failed: usize, total: usize },

    /// Updating the project libraries stopped starting new projects after
    /// reaching the failure threshold.
    #[error("update aborted after {threshold} failures; {not_attempted} projects not attempted")]
    ProjectUpdateAborted {
        threshold: usize,
        not_attempted: usize,
    },

    /// The repository a project would be copied from is being modified.
    #[error(
        "cannot copy {}: it is in the middle of an operation ({marker}); finish or stop it and retry",
        path.display()
    )]
    ProjectBusy { path: PathBuf, marker: String },

    /// The repository a project would be copied from has nothing to copy.
    #[error("cannot copy {}: the repository has no commits", path.display())]
    ProjectWithoutCommits { path: PathBuf },

    /// A project keeps part of its git state outside itself.
    #[error(
        "cannot copy {}: {} is a link, so the copy would share it with the source",
        path.display(),
        entry.display()
    )]
    ProjectGitStateShared { path: PathBuf, entry: PathBuf },

    /// The git directory of a project could not be read.
    #[error("cannot read {}: {source}", path.display())]
    ReadGitDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Copying a project out of the library failed.
    #[error("copying {} into {}: {reason}", from.display(), path.display())]
    CopyProject {
        from: PathBuf,
        path: PathBuf,
        reason: String,
    },

    /// A failed copy left a directory that could not be removed.
    #[error(
        "copying into {} failed ({reason}), and the partial copy could not be removed: {source}",
        path.display()
    )]
    CleanFailedCopy {
        path: PathBuf,
        reason: String,
        #[source]
        source: io::Error,
    },

    /// A value could not be rendered as JSON.
    #[error("rendering JSON: {0}")]
    Json(#[from] serde_json::Error),
}
