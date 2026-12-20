//! Agent guidance: the instructions seeded into a bay and the skills bundled
//! with the binary.

use std::borrow::Cow;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::bay::abbreviate_home;
use crate::config;
use crate::error::Error;

/// File name of the instructions written to a bay's root.
pub const INSTRUCTIONS_FILE_NAME: &str = "AGENTS.md";

/// Default root of the user's skill store, as written in help and errors.
pub const DEFAULT_SKILLS_DIRECTORY: &str = "~/.agents";

/// Directory inside a skill store that holds skills.
const SKILLS_DIRECTORY: &str = "skills";

/// File name of a skill's instructions.
const SKILL_FILE_NAME: &str = "SKILL.md";

/// Temporary file used while replacing a skill's instructions.
const SKILL_TEMP_FILE_NAME: &str = ".SKILL.md.tmp";

/// The instructions written to a bay's root.
///
/// The text is one asset, independent of the bay it is written to, so it can
/// later be replaced by a configured file without changing how it is seeded.
pub fn instructions() -> &'static str {
    include_str!("../assets/agent-instructions.md")
}

/// Writes the agent instructions into a bay that is being created.
pub fn write_instructions(bay: &Path) -> Result<(), Error> {
    let path = bay.join(INSTRUCTIONS_FILE_NAME);
    fs::write(&path, instructions())
        .map_err(|source| Error::WriteAgentInstructions { path, source })
}

/// A skill bundled into the binary.
///
/// An installable skill has two halves. The stub is the whole of what
/// `bay skills install` writes: it tells an agent to run `bay skills get`, so
/// an installed copy cannot carry guidance that a later `bay` has replaced. The
/// guide is what `bay skills get` prints, and it is the only copy of the
/// guidance the skill holds. A guide with no stub is not installed; it is
/// reached from another bundled guide with `bay skills get`.
#[derive(Debug)]
pub struct Skill {
    /// The skill's name, which is also its directory name.
    pub name: &'static str,
    /// The stub written into a skill store, when the skill has one.
    stub: Option<&'static str>,
    /// The description of a guide with no stub. A stubbed skill records its
    /// description in the stub's frontmatter.
    description: Option<&'static str>,
    /// The guide `bay skills get` prints.
    pub guide: &'static str,
}

const BUNDLED: &[Skill] = &[
    Skill {
        name: "workbay",
        stub: Some(include_str!("../skills/workbay/SKILL.md")),
        description: None,
        guide: include_str!("../assets/skills/workbay.md"),
    },
    Skill {
        name: "working-in-a-bay",
        stub: Some(include_str!("../skills/working-in-a-bay/SKILL.md")),
        description: None,
        guide: include_str!("../assets/skills/working-in-a-bay.md"),
    },
    Skill {
        name: "workbay-admin",
        stub: None,
        description: Some(
            "Setup and maintenance reference for Workbay: the user configuration, the bundled agent skills, shell integration, and moving the shell into a bay. Load it from `workbay` with `bay skills get workbay-admin` when you need to configure `bay`, manage installed skills, or set up shell integration.",
        ),
        guide: include_str!("../assets/skills/workbay-admin.md"),
    },
];

impl Skill {
    /// Every bundled skill, in bundle order.
    pub fn all() -> &'static [Skill] {
        BUNDLED
    }

    /// The bundled skills that have a stub, in the order they are installed.
    pub fn stubbed() -> impl Iterator<Item = &'static Skill> {
        BUNDLED.iter().filter(|skill| skill.stub.is_some())
    }

    /// Finds a bundled skill by name.
    pub fn find(name: &str) -> Option<&'static Skill> {
        BUNDLED.iter().find(|skill| skill.name == name)
    }

    /// The stub written into a skill store.
    ///
    /// Only a skill with a stub can be installed, checked, updated, or removed.
    pub fn stub(&self) -> &'static str {
        self.stub
            .expect("a bundled guide with no stub has no stub text")
    }

    /// The skill's description, which tells an agent when to load it.
    pub fn description(&self) -> String {
        match self.stub {
            Some(_) => self.frontmatter().description.into_owned(),
            None => self
                .description
                .expect("a bundled guide with no stub records a description")
                .to_owned(),
        }
    }

    /// The stub's revision.
    ///
    /// The revision is not part of the guidance; it exists only so that a stub
    /// written by a newer `bay` is not silently replaced by an older one. It is
    /// bumped by one whenever the stub text changes.
    pub fn revision(&self) -> u64 {
        self.frontmatter()
            .version
            .as_deref()
            .and_then(parse_revision)
            .expect("bundled stubs record an integer revision")
    }

    fn frontmatter(&self) -> Frontmatter<'static> {
        Frontmatter::parse(self.stub())
            .unwrap_or_else(|| panic!("bundled skill {} has unreadable frontmatter", self.name))
    }

    /// Renders the guide as JSON, with the skill's description.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            description: String,
            content: &'a str,
        }

        let view = View {
            name: self.name,
            description: self.description(),
            content: self.guide,
        };

        Ok(serde_json::to_string_pretty(&view)?)
    }

    /// Renders the catalog for a person.
    pub fn catalog() -> String {
        let blocks: Vec<String> = BUNDLED
            .iter()
            .map(|skill| format!("{}\n  {}", skill.name, skill.description()))
            .collect();

        blocks.join("\n\n") + "\n"
    }

    /// Renders the catalog as JSON.
    pub fn catalog_to_json() -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            description: String,
        }

        let views: Vec<View> = BUNDLED
            .iter()
            .map(|skill| View {
                name: skill.name,
                description: skill.description(),
            })
            .collect();

        Ok(serde_json::to_string_pretty(&views)?)
    }
}

/// The fields bay reads from a skill's YAML frontmatter.
struct Frontmatter<'a> {
    name: Cow<'a, str>,
    description: Cow<'a, str>,
    version: Option<Cow<'a, str>>,
}

impl<'a> Frontmatter<'a> {
    /// Reads a skill's frontmatter, accepting the one-line scalar values the
    /// bundled stubs use.
    fn parse(content: &'a str) -> Option<Self> {
        let rest = content
            .strip_prefix("---\n")
            .or_else(|| content.strip_prefix("---\r\n"))?;
        let end = rest.find("\n---")?;
        let block = &rest[..end];

        let mut name = None;
        let mut description = None;
        let mut version = None;
        let mut in_metadata = false;

        for line in block.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }

            let indented = line.starts_with(' ') || line.starts_with('\t');
            let (key, value) = trimmed.split_once(':')?;
            if !indented {
                in_metadata = key == "metadata";
            }

            let value = scalar(value.trim());
            match (indented, key) {
                (false, "name") => name = Some(value),
                (false, "description") => description = Some(value),
                (true, "version") if in_metadata => version = Some(value),
                _ => {}
            }
        }

        Some(Self {
            name: name?,
            description: description?,
            version,
        })
    }
}

/// Reads a frontmatter value, unescaping JSON-quoted strings.
fn scalar(value: &str) -> Cow<'_, str> {
    if value.starts_with('"') {
        serde_json::from_str::<String>(value)
            .map(Cow::Owned)
            .unwrap_or(Cow::Borrowed(value))
    } else {
        Cow::Borrowed(value)
    }
}

/// Reads a stub's revision, which is a plain integer.
fn parse_revision(value: &str) -> Option<u64> {
    value.parse::<u64>().ok()
}

/// The state of one bundled stub in a skill store.
#[derive(Debug)]
pub enum State {
    /// Nothing is installed at the skill's path.
    Missing { path: PathBuf },
    /// The installed file is the bundled stub, byte for byte.
    Current { revision: u64, path: PathBuf },
    /// The installed stub is an older revision than the bundled one.
    Older { revision: u64, path: PathBuf },
    /// The installed stub is a newer revision than the bundled one.
    Newer { revision: u64, path: PathBuf },
    /// The installed file is not something bay can account for.
    Unexpected {
        path: PathBuf,
        revision: Option<u64>,
        reason: String,
    },
}

impl State {
    /// The path the stub occupies, or would occupy.
    pub fn path(&self) -> &Path {
        match self {
            State::Missing { path }
            | State::Current { path, .. }
            | State::Older { path, .. }
            | State::Newer { path, .. }
            | State::Unexpected { path, .. } => path,
        }
    }

    /// The revision the installed file records, when it records an integer.
    pub fn revision(&self) -> Option<u64> {
        match self {
            State::Missing { .. } => None,
            State::Current { revision, .. }
            | State::Older { revision, .. }
            | State::Newer { revision, .. } => Some(*revision),
            State::Unexpected { revision, .. } => *revision,
        }
    }

    /// Why the installed file is unexpected, when that is the state.
    pub fn reason(&self) -> Option<&str> {
        match self {
            State::Unexpected { reason, .. } => Some(reason),
            _ => None,
        }
    }

    /// The state's name in `--json` output.
    fn label(&self) -> &'static str {
        match self {
            State::Missing { .. } => "not_installed",
            State::Current { .. } => "current",
            State::Older { .. } => "older",
            State::Newer { .. } => "newer",
            State::Unexpected { .. } => "unexpected",
        }
    }
}

/// A bundled skill that has a stub, and the state of its stub in a skill store.
#[derive(Debug)]
pub struct Inspection {
    skill: &'static Skill,
    state: State,
}

impl Inspection {
    /// Renders the state for a person.
    pub fn describe(&self, root: &Path, home: Option<OsString>) -> String {
        let path = abbreviate_home(self.state.path(), home.clone());
        let bundled = self.skill.revision();

        let detail = match &self.state {
            State::Missing { .. } => {
                format!("not installed under {}", abbreviate_home(root, home))
            }
            State::Current { revision, .. } => {
                format!("current at {path}, revision {revision}")
            }
            State::Older { revision, .. } => format!(
                "older at {path}, revision {revision} installed, revision {bundled} bundled"
            ),
            State::Newer { revision, .. } => format!(
                "newer at {path}, revision {revision} installed, revision {bundled} bundled"
            ),
            State::Unexpected { reason, .. } => format!("unexpected at {path}: {reason}"),
        };

        format!("{}\n  {detail}", self.skill.name)
    }

    /// Renders the states as JSON.
    pub fn to_json(list: &[Inspection]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            path: String,
            state: &'a str,
            installed_revision: Option<u64>,
            bundled_revision: u64,
            reason: Option<&'a str>,
        }

        let views: Vec<View> = list
            .iter()
            .map(|inspection| View {
                name: inspection.skill.name,
                path: inspection.state.path().to_string_lossy().into_owned(),
                state: inspection.state.label(),
                installed_revision: inspection.state.revision(),
                bundled_revision: inspection.skill.revision(),
                reason: inspection.state.reason(),
            })
            .collect();

        Ok(serde_json::to_string_pretty(&views)?)
    }
}

/// A skill that `bay skills install` wrote or found already installed.
#[derive(Debug)]
pub struct Installed {
    name: String,
    revision: u64,
    path: PathBuf,
    changed: bool,
}

impl Installed {
    /// Renders the installation for a person.
    pub fn describe(&self, home: Option<OsString>) -> String {
        let path = abbreviate_home(&self.path, home);
        if self.changed {
            format!(
                "✓ Installed {} skill {} to {path}",
                self.name, self.revision
            )
        } else {
            format!(
                "✓ {} skill {} is already installed at {path}",
                self.name, self.revision
            )
        }
    }

    /// Renders the installations as JSON.
    pub fn to_json(items: &[Installed]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            revision: u64,
            path: String,
            changed: bool,
        }

        let views: Vec<View> = items
            .iter()
            .map(|item| View {
                name: &item.name,
                revision: item.revision,
                path: item.path.to_string_lossy().into_owned(),
                changed: item.changed,
            })
            .collect();

        Ok(serde_json::to_string_pretty(&views)?)
    }
}

/// A skill that `bay skills update` refreshed or found already current.
#[derive(Debug)]
pub struct Updated {
    name: String,
    revision: u64,
    path: PathBuf,
    installed: bool,
    changed: bool,
}

impl Updated {
    /// Renders the update for a person.
    pub fn describe(&self, root: &Path, home: Option<OsString>) -> String {
        let store = abbreviate_home(root, home.clone());
        if !self.installed {
            return format!(
                "{} skill is not installed under {store}; run bay skills install --dir {store}",
                self.name
            );
        }

        let path = abbreviate_home(&self.path, home);
        if self.changed {
            format!("✓ Updated {} skill {} at {path}", self.name, self.revision)
        } else {
            format!(
                "✓ {} skill {} is already installed at {path}",
                self.name, self.revision
            )
        }
    }

    /// Renders the updates as JSON.
    pub fn to_json(items: &[Updated]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            revision: u64,
            path: String,
            installed: bool,
            changed: bool,
        }

        let views: Vec<View> = items
            .iter()
            .map(|item| View {
                name: &item.name,
                revision: item.revision,
                path: item.path.to_string_lossy().into_owned(),
                installed: item.installed,
                changed: item.changed,
            })
            .collect();

        Ok(serde_json::to_string_pretty(&views)?)
    }
}

/// A skill that `bay skills remove` deleted or found already absent.
#[derive(Debug)]
pub struct Removed {
    name: String,
    revision: Option<u64>,
    path: PathBuf,
    removed: bool,
}

impl Removed {
    /// Renders the removal for a person.
    pub fn describe(&self, root: &Path, home: Option<OsString>) -> String {
        if !self.removed {
            return format!(
                "{} skill is not installed under {}",
                self.name,
                abbreviate_home(root, home)
            );
        }

        let path = abbreviate_home(&self.path, home);
        match self.revision {
            Some(revision) => format!("✓ Removed {} skill {revision} at {path}", self.name),
            None => format!("✓ Removed {} skill at {path}", self.name),
        }
    }

    /// Renders the removals as JSON.
    pub fn to_json(items: &[Removed]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            revision: Option<u64>,
            path: String,
            removed: bool,
        }

        let views: Vec<View> = items
            .iter()
            .map(|item| View {
                name: &item.name,
                revision: item.revision,
                path: item.path.to_string_lossy().into_owned(),
                removed: item.removed,
            })
            .collect();

        Ok(serde_json::to_string_pretty(&views)?)
    }
}

/// Resolves the root of the skill store, defaulting to `~/.agents`.
pub fn skill_root(directory: Option<PathBuf>, home: Option<OsString>) -> Result<PathBuf, Error> {
    let setting = if directory.is_some() {
        "--dir"
    } else {
        "the skill store"
    };
    let directory = directory.unwrap_or_else(|| PathBuf::from(DEFAULT_SKILLS_DIRECTORY));
    let path = config::setting_path(directory, setting, home)?;

    if path.is_absolute() {
        Ok(path)
    } else {
        Err(Error::NoHomeForSetting { setting })
    }
}

/// Reports each bundled stub's state under `root`.
pub fn status(root: &Path) -> Vec<Inspection> {
    Skill::stubbed()
        .map(|skill| Inspection {
            skill,
            state: inspect(skill, root),
        })
        .collect()
}

/// Reports the state of one bundled stub under `root`.
///
/// A file bay cannot read is a state rather than an error, so that `status` can
/// report it and `install --force` can replace it.
fn inspect(skill: &Skill, root: &Path) -> State {
    let path = skill_path(root, skill);
    match fs::read_to_string(&path) {
        Ok(content) => state_of(skill, &content, path),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            // A link whose target is gone occupies the path without holding a
            // skill, and only `remove` can take the link away.
            if is_dangling_link(&path) {
                State::Unexpected {
                    path,
                    revision: None,
                    reason: "the file is a symbolic link whose target is missing".to_owned(),
                }
            } else if path.parent().is_some_and(is_dangling_link) {
                State::Unexpected {
                    path,
                    revision: None,
                    reason: "the skill directory is a symbolic link whose target is missing"
                        .to_owned(),
                }
            } else {
                State::Missing { path }
            }
        }
        Err(source) => State::Unexpected {
            path,
            revision: None,
            reason: format!("the file could not be read: {source}"),
        },
    }
}

/// Whether `path` is a symbolic link whose target is missing.
fn is_dangling_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
        && fs::metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// Classifies the file installed at a bundled skill's path.
fn state_of(skill: &Skill, content: &str, path: PathBuf) -> State {
    let bundled = skill.revision();
    let Some(frontmatter) = Frontmatter::parse(content) else {
        return State::Unexpected {
            path,
            revision: None,
            reason: "the file has no readable frontmatter".to_owned(),
        };
    };

    let revision = frontmatter.version.as_deref().and_then(parse_revision);

    if frontmatter.name.as_ref() != skill.name {
        return State::Unexpected {
            path,
            revision,
            reason: format!(
                "the file names the skill \"{}\", not \"{}\"",
                frontmatter.name, skill.name
            ),
        };
    }

    let Some(installed) = revision else {
        let reason = match frontmatter.version.as_deref() {
            Some(value) => {
                format!("the file records revision \"{value}\", which is not an integer")
            }
            None => "the file records no revision".to_owned(),
        };
        return State::Unexpected {
            path,
            revision: None,
            reason,
        };
    };

    if content == skill.stub() {
        State::Current {
            revision: installed,
            path,
        }
    } else if installed < bundled {
        State::Older {
            revision: installed,
            path,
        }
    } else if installed > bundled {
        State::Newer {
            revision: installed,
            path,
        }
    } else {
        State::Unexpected {
            path,
            revision: Some(installed),
            reason: format!(
                "the file records revision {installed}, but differs from the stub bundled with bay {}",
                bay_version()
            ),
        }
    }
}

/// Installs every bundled stub under `root`.
pub fn install_all(root: &Path, force: bool) -> Result<Vec<Installed>, Error> {
    Skill::stubbed()
        .map(|skill| install(skill, root, force))
        .collect()
}

fn install(skill: &Skill, root: &Path, force: bool) -> Result<Installed, Error> {
    let state = inspect(skill, root);
    let path = state.path().to_path_buf();

    let changed = match &state {
        State::Current { .. } => false,
        State::Missing { .. } => {
            write_skill(&path, skill)?;
            true
        }
        _ if force => {
            write_skill(&path, skill)?;
            true
        }
        State::Older { revision, .. } => {
            return Err(Error::SkillOlder {
                path,
                directory: root.to_path_buf(),
                name: skill.name,
                installed: *revision,
                bundled: skill.revision(),
            });
        }
        State::Newer { revision, .. } => {
            return Err(Error::SkillDowngrade {
                path,
                directory: root.to_path_buf(),
                name: skill.name,
                installed: *revision,
                bundled: skill.revision(),
            });
        }
        State::Unexpected { reason, .. } => {
            return Err(Error::SkillUnexpected {
                path,
                directory: root.to_path_buf(),
                reason: reason.clone(),
            });
        }
    };

    Ok(Installed {
        name: skill.name.to_owned(),
        revision: skill.revision(),
        path,
        changed,
    })
}

/// Updates every bundled stub already installed under `root`.
pub fn update_all(root: &Path, force: bool) -> Result<Vec<Updated>, Error> {
    Skill::stubbed()
        .map(|skill| update(skill, root, force))
        .collect()
}

fn update(skill: &Skill, root: &Path, force: bool) -> Result<Updated, Error> {
    let state = inspect(skill, root);
    let path = state.path().to_path_buf();
    let installed = !matches!(state, State::Missing { .. });

    let changed = match &state {
        State::Missing { .. } | State::Current { .. } => false,
        State::Older { .. } => {
            write_skill(&path, skill)?;
            true
        }
        State::Newer { revision, .. } => {
            if !force {
                return Err(Error::SkillDowngrade {
                    path,
                    directory: root.to_path_buf(),
                    name: skill.name,
                    installed: *revision,
                    bundled: skill.revision(),
                });
            }
            write_skill(&path, skill)?;
            true
        }
        State::Unexpected { reason, .. } => {
            if !force {
                return Err(Error::SkillUnexpected {
                    path,
                    directory: root.to_path_buf(),
                    reason: reason.clone(),
                });
            }
            write_skill(&path, skill)?;
            true
        }
    };

    Ok(Updated {
        name: skill.name.to_owned(),
        revision: skill.revision(),
        path,
        installed,
        changed,
    })
}

/// Removes every bundled stub installed under `root`.
pub fn remove_all(root: &Path, force: bool) -> Result<Vec<Removed>, Error> {
    Skill::stubbed()
        .map(|skill| remove(skill, root, force))
        .collect()
}

fn remove(skill: &Skill, root: &Path, force: bool) -> Result<Removed, Error> {
    let state = inspect(skill, root);
    let installed_path = state.path().to_path_buf();

    let removed_path = match &state {
        State::Missing { .. } => None,
        State::Current { .. } | State::Older { .. } => {
            Some(remove_installed_stub(&installed_path)?)
        }
        State::Newer { revision, .. } => {
            if !force {
                return Err(Error::SkillNewerNotRemoved {
                    path: installed_path,
                    directory: root.to_path_buf(),
                    name: skill.name,
                    installed: *revision,
                    bundled: skill.revision(),
                });
            }
            Some(remove_installed_stub(&installed_path)?)
        }
        State::Unexpected { reason, .. } => {
            if !force {
                return Err(Error::SkillUnexpectedNotRemoved {
                    path: installed_path,
                    directory: root.to_path_buf(),
                    reason: reason.clone(),
                });
            }
            Some(remove_installed_stub(&installed_path)?)
        }
    };

    let removed = removed_path.is_some();
    Ok(Removed {
        name: skill.name.to_owned(),
        revision: state.revision(),
        path: removed_path.unwrap_or(installed_path),
        removed,
    })
}

/// Deletes an installed stub without deleting through the links it knows.
///
/// A store may link the whole skill directory rather than `SKILL.md`, which is
/// what a dotfile tool leaves behind; the file bay writes to then lives in the
/// tool's repository. Unlinking the directory takes the skill out of the store
/// and leaves the target alone, so there is no empty directory left to tidy. A
/// linked `SKILL.md` is unlinked the same way. A directory where the file belongs
/// is removed with `remove_dir`, which is non-recursive: a directory holding
/// anything is refused rather than emptied. Anything else occupying the skill's
/// own directory, such as a file, is removed, since no stub can be there.
///
/// Returns the path that was removed, which is the store's skill directory when
/// that is what was linked.
fn remove_installed_stub(path: &Path) -> Result<PathBuf, Error> {
    let directory = path.parent();

    if let Some(directory) = directory
        && let Ok(metadata) = fs::symlink_metadata(directory)
    {
        // An occupied skill directory is a link bay unlinks, or something that
        // is not a directory at all, which only `--force` reaches because the
        // state is unexpected.
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            fs::remove_file(directory).map_err(|source| Error::RemoveSkill {
                path: directory.to_path_buf(),
                source,
            })?;
            return Ok(directory.to_path_buf());
        }
    }

    let metadata = fs::symlink_metadata(path).map_err(|source| Error::RemoveSkill {
        path: path.to_path_buf(),
        source,
    })?;
    let remove_error = |source| Error::RemoveSkill {
        path: path.to_path_buf(),
        source,
    };

    if metadata.is_dir() {
        fs::remove_dir(path).map_err(remove_error)?;
    } else {
        fs::remove_file(path).map_err(remove_error)?;
    }

    // A directory holding anything else is not a leftover from this install, and
    // a failure to remove an empty one leaves nothing the stub still needs.
    if let Some(directory) = directory {
        let _ = fs::remove_dir(directory);
    }

    Ok(path.to_path_buf())
}

fn write_skill(path: &Path, skill: &Skill) -> Result<(), Error> {
    let write_error = |source| Error::WriteSkill {
        path: path.to_path_buf(),
        source,
    };

    if let Some(directory) = path.parent() {
        if let Ok(metadata) = fs::symlink_metadata(directory) {
            // A link that resolves to a directory is kept, so a store managed by
            // a dotfile tool keeps its link. A link whose target is gone, a link
            // to something that is not a directory, and anything else occupying
            // the path are replaced so the stub has a directory to live in. Only
            // `install --force` reaches this, because the state is unexpected.
            let usable = if metadata.file_type().is_symlink() {
                fs::metadata(directory).is_ok_and(|target| target.is_dir())
            } else {
                metadata.is_dir()
            };
            if !usable {
                fs::remove_file(directory).map_err(write_error)?;
            }
        }
        fs::create_dir_all(directory).map_err(write_error)?;
    }

    // A link that resolves to a regular file is written through, so a store
    // managed by a dotfile tool keeps its link. A link that resolves to nothing,
    // or to something that is not a regular file, is replaced by a regular file
    // rather than being followed.
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() {
            if fs::metadata(path).is_ok_and(|target| target.is_file()) {
                return fs::write(path, skill.stub()).map_err(write_error);
            }
            fs::remove_file(path).map_err(write_error)?;
        } else if metadata.is_dir() {
            // Non-recursive, so a directory holding anything is refused rather
            // than emptied.
            fs::remove_dir(path).map_err(write_error)?;
        }
    }

    let temp = path.with_file_name(SKILL_TEMP_FILE_NAME);
    let result = write_replacing(&temp, path, skill.stub());
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Writes a skill to a temporary file and renames it into place, so an
/// interrupted write cannot leave a truncated skill behind.
fn write_replacing(temp: &Path, path: &Path, text: &str) -> Result<(), Error> {
    let write_error = |source| Error::WriteSkill {
        path: path.to_path_buf(),
        source,
    };

    let mut file = fs::File::create(temp).map_err(write_error)?;
    file.write_all(text.as_bytes()).map_err(write_error)?;
    file.sync_all().map_err(write_error)?;
    drop(file);
    fs::rename(temp, path).map_err(write_error)?;

    // A rename is only durable once the directory holding it is synced.
    if let Some(directory) = path.parent() {
        fs::File::open(directory)
            .and_then(|directory| directory.sync_all())
            .map_err(write_error)?;
    }

    Ok(())
}

fn skill_path(root: &Path, skill: &Skill) -> PathBuf {
    root.join(SKILLS_DIRECTORY)
        .join(skill.name)
        .join(SKILL_FILE_NAME)
}

/// Describes every installed stub that is not the bundled one.
///
/// Returns nothing when no stub is installed or every installed stub is
/// current. A missing stub is not stale: a bay's instructions can still load
/// the guide with `bay skills get`.
pub fn stale_skill_warnings(home: Option<OsString>) -> Vec<String> {
    let Ok(root) = skill_root(None, home.clone()) else {
        return Vec::new();
    };

    Skill::stubbed()
        .filter_map(|skill| stale_warning(skill, &inspect(skill, &root), home.clone()))
        .collect()
}

/// Describes one installed stub that is not the bundled one.
fn stale_warning(skill: &Skill, state: &State, home: Option<OsString>) -> Option<String> {
    let bundled = skill.revision();

    match state {
        State::Missing { .. } | State::Current { .. } => None,
        State::Older { revision, .. } => Some(format!(
            "the installed {} skill is revision {revision}, older than the revision {bundled} bundled with bay {}. Run bay skills update to refresh it",
            skill.name,
            bay_version()
        )),
        State::Newer { revision, .. } => Some(format!(
            "the installed {} skill is revision {revision}, newer than the revision {bundled} bundled with bay {}. It was installed by a newer version of bay. Run bay skills update --force to downgrade it",
            skill.name,
            bay_version()
        )),
        State::Unexpected { reason, .. } => Some(format!(
            "the installed {} skill at {} is unrecognised ({reason}); run bay skills install --force to replace it, or remove the path by hand when --force cannot",
            skill.name,
            abbreviate_home(state.path(), home)
        )),
    }
}

/// The version of the running binary.
fn bay_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// The largest guide `bay skills get` may print, in bytes.
    ///
    /// The cap is sized so the guide fits inside the tightest default
    /// command-output window of the harnesses this project supports, which is
    /// what keeps the whole guide visible to an agent that runs the command.
    /// The number and the sources for it are in
    /// docs/research/agent-skill-distribution.md.
    const GUIDE_SIZE_CAP: usize = 20 * 1024;

    fn workbay() -> &'static Skill {
        Skill::find("workbay").expect("the workbay skill is bundled")
    }

    fn home(directory: &TempDir) -> Option<OsString> {
        Some(directory.path().as_os_str().to_owned())
    }

    fn skill_path_in(root: &Path) -> PathBuf {
        skill_path(root, workbay())
    }

    fn write_installed(root: &Path, content: &str) {
        let path = skill_path_in(root);
        fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the directory");
        fs::write(path, content).expect("writes the skill");
    }

    /// Writes bytes that are not valid UTF-8 at the bundled skill's path.
    fn write_bytes(root: &Path, content: &[u8]) {
        let path = skill_path_in(root);
        fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the directory");
        fs::write(path, content).expect("writes the skill");
    }

    /// The bundled stub with its revision replaced.
    fn with_revision(revision: &str) -> String {
        workbay().stub().replace(
            &format!("version: \"{}\"", workbay().revision()),
            &format!("version: \"{revision}\""),
        )
    }

    #[test]
    fn instructions_point_at_the_bundled_skills() {
        let text = instructions();

        assert!(text.contains("bay skills get working-in-a-bay"));
        assert!(text.contains("bay skills get workbay"));
        assert!(text.contains("bay skills get workbay-admin"));
        assert!(text.contains("bay add"));
        assert!(text.contains("bay close"));
        assert!(text.contains("workbay.json"));
        assert!(text.contains("the bay has been archived"));
    }

    #[test]
    fn instructions_point_only_at_bundled_skills() {
        let text = instructions();
        let prefix = "bay skills get ";
        let mut names = Vec::new();
        for (index, _) in text.match_indices(prefix) {
            let rest = &text[index + prefix.len()..];
            let end = rest
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
                .unwrap_or(rest.len());
            names.push(&rest[..end]);
        }

        assert!(names.contains(&"working-in-a-bay"), "{names:?}");
        assert!(names.contains(&"workbay"), "{names:?}");
        for name in names {
            assert!(Skill::find(name).is_some(), "{name} is not bundled");
        }
    }

    #[test]
    fn each_stub_points_at_its_own_guide() {
        for skill in Skill::stubbed() {
            let stub = skill.stub();
            assert!(
                stub.contains(&format!("`bay skills get {}`", skill.name)),
                "the {} stub does not name its own guide: {stub}",
                skill.name,
            );
        }
    }

    #[test]
    fn stubbed_skills_have_matching_frontmatter() {
        for skill in Skill::stubbed() {
            let frontmatter = skill.frontmatter();

            assert_eq!(frontmatter.name.as_ref(), skill.name);
            assert!(!frontmatter.description.trim().is_empty());
            assert!(
                frontmatter
                    .version
                    .as_deref()
                    .and_then(parse_revision)
                    .is_some(),
                "{} records no integer revision",
                skill.name
            );
        }
    }

    #[test]
    fn guides_without_a_stub_are_bundled_with_a_description() {
        let admin = Skill::find("workbay-admin").expect("the workbay-admin guide is bundled");

        assert!(!Skill::stubbed().any(|skill| skill.name == admin.name));
        assert!(!admin.description().trim().is_empty());
        assert!(!admin.guide.starts_with("---"));
    }

    #[test]
    fn workbay_guide_indexes_the_admin_guide() {
        let guide = workbay().guide;

        for command in ["bay config init", "bay shell init <shell>", "bay cd <slug>"] {
            assert!(guide.contains(command), "the guide does not name {command}");
        }
        assert!(guide.contains("bay skills get <name>"));
        assert!(guide.contains("bay skills get workbay-admin"));
    }

    #[test]
    fn guides_stay_within_the_output_window() {
        for skill in Skill::all() {
            assert!(
                skill.guide.len() <= GUIDE_SIZE_CAP,
                "the {} guide is {} bytes, over the {GUIDE_SIZE_CAP}-byte cap",
                skill.name,
                skill.guide.len()
            );
        }
    }

    #[test]
    fn frontmatter_reads_quoted_values() {
        let frontmatter = Frontmatter::parse(
            "---\nname: \"demo\"\ndescription: \"A demo: with a colon\"\nmetadata:\n  version: \"2\"\n---\nbody\n",
        )
        .expect("parses");

        assert_eq!(frontmatter.name.as_ref(), "demo");
        assert_eq!(frontmatter.description.as_ref(), "A demo: with a colon");
        assert_eq!(
            frontmatter.version.as_deref().and_then(parse_revision),
            Some(2)
        );
    }

    #[test]
    fn frontmatter_reads_crlf_and_comments() {
        let frontmatter = Frontmatter::parse(
            "---\r\nname: \"demo\"\r\ndescription: \"A demo\"\r\n# a comment\r\nmetadata:\r\n  version: \"3\"\r\n---\r\nbody\r\n",
        )
        .expect("parses");

        assert_eq!(frontmatter.name.as_ref(), "demo");
        assert_eq!(frontmatter.description.as_ref(), "A demo");
        assert_eq!(
            frontmatter.version.as_deref().and_then(parse_revision),
            Some(3)
        );
    }

    #[test]
    fn frontmatter_requires_a_name_and_description() {
        assert!(Frontmatter::parse("no frontmatter").is_none());
        assert!(Frontmatter::parse("---\nname: \"demo\"\n---\n").is_none());
        assert!(Frontmatter::parse("---\ndescription: \"demo\"\n---\n").is_none());
    }

    #[test]
    fn status_reports_a_missing_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");

        let reported = status(&root);

        assert!(matches!(reported[0].state, State::Missing { .. }));
        assert_eq!(reported[0].state.revision(), None);
    }

    #[test]
    fn status_reports_a_current_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, workbay().stub());

        let reported = status(&root);

        assert!(matches!(
            reported[0].state,
            State::Current { revision, .. } if revision == workbay().revision()
        ));
    }

    #[test]
    fn status_reports_an_older_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("0"));

        let reported = status(&root);

        assert!(matches!(
            reported[0].state,
            State::Older { revision: 0, .. }
        ));
    }

    #[test]
    fn status_reports_a_newer_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("9"));

        let reported = status(&root);

        assert!(matches!(
            reported[0].state,
            State::Newer { revision: 9, .. }
        ));
    }

    #[test]
    fn status_reports_a_file_without_frontmatter() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason == "the file has no readable frontmatter"
        ));
    }

    #[test]
    fn status_reports_a_foreign_name() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(
            &root,
            "---\nname: \"other\"\ndescription: \"Another skill\"\nmetadata:\n  version: \"1\"\n---\n",
        );

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: Some(1), reason, .. }
                if reason.contains("not \"workbay\"")
        ));
    }

    #[test]
    fn status_reports_a_stub_without_a_revision() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(
            &root,
            "---\nname: \"workbay\"\ndescription: \"A workbay skill\"\n---\n",
        );

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason == "the file records no revision"
        ));
    }

    #[test]
    fn status_reports_a_non_integer_revision() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("one"));

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason.contains("not an integer")
        ));
    }

    #[test]
    fn status_reports_different_text_at_the_bundled_revision() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let content = format!("{}\nCustom note\n", workbay().stub());
        write_installed(&root, &content);

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision, reason, .. }
                if *revision == Some(workbay().revision())
                    && reason.contains("differs from the stub")
        ));
    }

    #[test]
    fn status_reports_a_directory_at_the_skill_path() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        fs::create_dir_all(skill_path_in(&root)).expect("creates a directory");

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason.starts_with("the file could not be read:")
        ));
    }

    #[test]
    fn status_reports_a_file_that_is_not_utf8() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_bytes(&root, &[0xff, 0xfe, 0x00]);

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason.starts_with("the file could not be read:")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn status_reports_a_dangling_symlink() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let path = skill_path_in(&root);
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("creates the skill directory");
        symlink(directory.path().join("missing/SKILL.md"), &path).expect("creates the symlink");

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason.contains("target is missing")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn status_reports_a_dangling_skill_directory_link() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        symlink(directory.path().join("missing"), &skill_directory)
            .expect("creates the directory link");

        let reported = status(&root);

        assert!(matches!(
            &reported[0].state,
            State::Unexpected { revision: None, reason, .. }
                if reason.contains("skill directory is a symbolic link whose target is missing")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn status_reports_a_directory_link_without_a_stub_as_missing() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let dotfiles = directory.path().join("dotfiles").join(workbay().name);
        fs::create_dir_all(&dotfiles).expect("creates the target directory");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        symlink(&dotfiles, &skill_directory).expect("creates the directory link");

        let reported = status(&root);

        assert!(matches!(reported[0].state, State::Missing { .. }));
    }

    #[test]
    fn status_prints_json() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, workbay().stub());

        let reported = status(&root);
        let json = Inspection::to_json(&reported).expect("renders JSON");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");

        assert_eq!(
            value[0]["path"],
            serde_json::json!(skill_path_in(&root).to_string_lossy())
        );
        assert_eq!(value[0]["state"], serde_json::json!("current"));
        assert_eq!(
            value[0]["installed_revision"],
            serde_json::json!(workbay().revision())
        );
        assert_eq!(
            value[0]["bundled_revision"],
            serde_json::json!(workbay().revision())
        );
        assert!(value[0]["reason"].is_null(), "{value}");
        assert_eq!(value[1]["state"], serde_json::json!("not_installed"));
        assert!(value[1]["installed_revision"].is_null(), "{value}");
        assert!(value[1]["reason"].is_null(), "{value}");
    }

    #[test]
    fn status_json_explains_an_unexpected_file() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let reported = status(&root);
        let json = Inspection::to_json(&reported).expect("renders JSON");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");

        assert_eq!(value[0]["state"], serde_json::json!("unexpected"));
        assert_eq!(
            value[0]["reason"],
            serde_json::json!("the file has no readable frontmatter")
        );
    }

    #[test]
    fn inspection_describes_every_state() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");

        let missing = status(&root);
        assert_eq!(
            missing[0].describe(&root, home(&directory)),
            "workbay\n  not installed under ~/store"
        );

        write_installed(&root, workbay().stub());
        let current = status(&root);
        assert_eq!(
            current[0].describe(&root, home(&directory)),
            "workbay\n  current at ~/store/skills/workbay/SKILL.md, revision 2"
        );

        write_installed(&root, &with_revision("0"));
        let older = status(&root);
        assert_eq!(
            older[0].describe(&root, home(&directory)),
            "workbay\n  older at ~/store/skills/workbay/SKILL.md, revision 0 installed, revision 2 bundled"
        );

        write_installed(&root, &with_revision("9"));
        let newer = status(&root);
        assert_eq!(
            newer[0].describe(&root, home(&directory)),
            "workbay\n  newer at ~/store/skills/workbay/SKILL.md, revision 9 installed, revision 2 bundled"
        );

        write_installed(&root, "different");
        let unexpected = status(&root);
        assert_eq!(
            unexpected[0].describe(&root, home(&directory)),
            "workbay\n  unexpected at ~/store/skills/workbay/SKILL.md: the file has no readable frontmatter"
        );
    }

    #[test]
    fn install_writes_every_bundled_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");

        let installed = install_all(&root, false).expect("installs");
        let skills: Vec<&Skill> = Skill::stubbed().collect();

        assert_eq!(installed.len(), skills.len());
        for (item, skill) in installed.iter().zip(skills) {
            assert!(item.changed);
            assert_eq!(item.revision, skill.revision());
            assert_eq!(
                fs::read_to_string(skill_path(&root, skill)).expect("reads the skill"),
                skill.stub()
            );
        }
    }

    #[test]
    fn install_reports_an_identical_stub_as_unchanged() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        install_all(&root, false).expect("installs");

        let installed = install_all(&root, false).expect("installs again");

        assert!(installed.iter().all(|item| !item.changed));
    }

    #[test]
    fn install_refuses_an_unexpected_file_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let error = install_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillUnexpected { .. }));
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            "different"
        );
    }

    #[test]
    fn install_refuses_an_older_stub_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let content = with_revision("0");
        write_installed(&root, &content);

        let error = install_all(&root, false).expect_err("refuses");

        assert!(matches!(
            error,
            Error::SkillOlder {
                installed: 0,
                bundled,
                ..
            } if bundled == workbay().revision()
        ));
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            content
        );
    }

    #[test]
    fn install_refuses_a_newer_stub_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("9"));

        let error = install_all(&root, false).expect_err("refuses");

        assert!(matches!(
            error,
            Error::SkillDowngrade {
                installed: 9,
                bundled,
                ..
            } if bundled == workbay().revision()
        ));
    }

    #[test]
    fn install_replaces_a_newer_stub_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("9"));

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn install_replaces_a_file_that_is_not_utf8_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_bytes(&root, &[0xff, 0xfe, 0x00]);

        let error = install_all(&root, false).expect_err("refuses");
        assert!(matches!(error, Error::SkillUnexpected { .. }));

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn install_replaces_a_different_file_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("0"));

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn update_refreshes_an_older_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("0"));

        let updated = update_all(&root, false).expect("updates");

        assert!(updated[0].installed);
        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn update_reports_a_current_stub_as_unchanged() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        install_all(&root, false).expect("installs");

        let updated = update_all(&root, false).expect("updates");

        assert!(updated.iter().all(|item| item.installed));
        assert!(updated.iter().all(|item| !item.changed));
    }

    #[test]
    fn update_reports_a_missing_skill_as_not_installed() {
        let directory = TempDir::new().expect("temp dir");

        let updated = update_all(directory.path(), false).expect("updates");

        assert!(updated.iter().all(|item| !item.installed));
        assert!(updated.iter().all(|item| !item.changed));
    }

    #[test]
    fn update_refuses_a_newer_stub_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let content = with_revision("9");
        write_installed(&root, &content);

        let error = update_all(&root, false).expect_err("refuses");

        assert!(matches!(
            error,
            Error::SkillDowngrade {
                installed: 9,
                bundled,
                ..
            } if bundled == workbay().revision()
        ));
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            content
        );
    }

    #[test]
    fn update_replaces_a_newer_stub_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("9"));

        let updated = update_all(&root, true).expect("updates");

        assert!(updated[0].installed);
        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn update_refuses_an_unexpected_file_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let error = update_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillUnexpected { .. }));
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            "different"
        );
    }

    #[test]
    fn update_replaces_an_unexpected_file_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let updated = update_all(&root, true).expect("updates");

        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn update_refuses_a_file_that_is_not_utf8() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_bytes(&root, &[0xff, 0xfe, 0x00]);

        let error = update_all(&root, false).expect_err("fails");

        assert!(matches!(error, Error::SkillUnexpected { .. }));
    }

    #[test]
    fn remove_deletes_an_installed_stub_and_its_empty_directory() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, workbay().stub());

        let removed = remove_all(&root, false).expect("removes");

        assert!(removed[0].removed);
        assert!(!skill_path_in(&root).exists());
        assert!(!root.join(SKILLS_DIRECTORY).join(workbay().name).exists());
        assert!(
            root.join(SKILLS_DIRECTORY).is_dir(),
            "the skills directory was removed"
        );
    }

    #[test]
    fn remove_leaves_a_directory_that_holds_something_else() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, workbay().stub());
        let notes = root
            .join(SKILLS_DIRECTORY)
            .join(workbay().name)
            .join("notes.md");
        fs::write(&notes, "notes").expect("writes a file beside the stub");

        remove_all(&root, false).expect("removes");

        assert!(notes.is_file());
        assert!(!skill_path_in(&root).exists());
    }

    #[test]
    fn remove_deletes_an_older_stub() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("0"));

        let removed = remove_all(&root, false).expect("removes");

        assert!(removed[0].removed);
        assert_eq!(removed[0].revision, Some(0));
        assert!(!skill_path_in(&root).exists());
    }

    #[test]
    fn remove_reports_a_missing_stub_as_not_installed() {
        let directory = TempDir::new().expect("temp dir");

        let removed = remove_all(directory.path(), false).expect("removes");

        assert!(removed.iter().all(|item| !item.removed));
        assert!(removed.iter().all(|item| item.revision.is_none()));
    }

    #[test]
    fn remove_refuses_a_newer_stub_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("9"));

        let error = remove_all(&root, false).expect_err("refuses");

        assert!(matches!(
            error,
            Error::SkillNewerNotRemoved {
                installed: 9,
                bundled,
                ..
            } if bundled == workbay().revision()
        ));
        assert!(skill_path_in(&root).is_file());
    }

    #[test]
    fn remove_deletes_a_newer_stub_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_revision("9"));

        let removed = remove_all(&root, true).expect("removes");

        assert!(removed[0].removed);
        assert!(!skill_path_in(&root).exists());
    }

    #[test]
    fn remove_refuses_an_unexpected_file_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let error = remove_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));
        assert!(skill_path_in(&root).is_file());
    }

    #[test]
    fn remove_deletes_an_unexpected_file_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let removed = remove_all(&root, true).expect("removes");

        assert!(removed[0].removed);
        assert_eq!(removed[0].revision, None);
        assert!(!skill_path_in(&root).exists());
    }

    #[test]
    fn remove_refuses_a_file_that_is_not_utf8() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_bytes(&root, &[0xff, 0xfe, 0x00]);

        let error = remove_all(&root, false).expect_err("fails");

        assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn remove_unlinks_a_dangling_symlink() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let path = skill_path_in(&root);
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("creates the skill directory");
        symlink(directory.path().join("missing/SKILL.md"), &path).expect("creates the symlink");

        let removed = remove_all(&root, true).expect("removes");

        assert!(removed[0].removed);
        assert!(
            fs::symlink_metadata(&path).is_err(),
            "the dangling link is still there"
        );
        assert!(!root.join(SKILLS_DIRECTORY).join(workbay().name).exists());
    }

    #[cfg(unix)]
    #[test]
    fn remove_unlinks_a_dangling_skill_directory_link() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        symlink(directory.path().join("missing"), &skill_directory)
            .expect("creates the directory link");

        let error = remove_all(&root, false).expect_err("refuses");
        assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));

        let removed = remove_all(&root, true).expect("removes");

        assert!(removed[0].removed);
        assert_eq!(removed[0].path, skill_directory);
        assert!(
            fs::symlink_metadata(&skill_directory).is_err(),
            "the dangling directory link is still there"
        );
        assert!(root.join(SKILLS_DIRECTORY).is_dir());
    }

    #[test]
    fn remove_deletes_a_file_at_the_skill_directory_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        fs::write(&skill_directory, "not a directory")
            .expect("writes a file at the directory path");

        let error = remove_all(&root, false).expect_err("refuses");
        assert!(matches!(error, Error::SkillUnexpectedNotRemoved { .. }));

        let removed = remove_all(&root, true).expect("removes");

        assert!(removed[0].removed);
        assert_eq!(removed[0].path, skill_directory);
        assert!(!skill_directory.exists());
        assert!(root.join(SKILLS_DIRECTORY).is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn install_replaces_a_dangling_symlink() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let target = directory.path().join("dotfiles").join(SKILL_FILE_NAME);
        fs::create_dir_all(target.parent().expect("has a parent"))
            .expect("creates the target directory");
        let path = skill_path_in(&root);
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("creates the skill directory");
        symlink(&target, &path).expect("creates the symlink");

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert_eq!(
            fs::read_to_string(&path).expect("reads the skill"),
            workbay().stub()
        );
        assert!(
            fs::symlink_metadata(&path)
                .expect("reads the path")
                .file_type()
                .is_file(),
            "the dangling link was not replaced with a regular file"
        );
        assert!(
            !target.exists(),
            "the link was followed into a missing target"
        );
    }

    #[cfg(unix)]
    #[test]
    fn remove_unlinks_a_symlinked_skill_directory_and_keeps_its_target() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let dotfiles = directory.path().join("dotfiles").join(workbay().name);
        fs::create_dir_all(&dotfiles).expect("creates the target directory");
        fs::write(dotfiles.join(SKILL_FILE_NAME), workbay().stub()).expect("writes the target");

        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        symlink(&dotfiles, &skill_directory).expect("creates the directory link");

        let removed = remove_all(&root, false).expect("removes");

        assert!(removed[0].removed);
        assert_eq!(removed[0].path, skill_directory);
        assert!(
            fs::symlink_metadata(&skill_directory).is_err(),
            "the store's directory link is still there"
        );
        assert_eq!(
            fs::read_to_string(dotfiles.join(SKILL_FILE_NAME)).expect("reads the target"),
            workbay().stub()
        );
    }

    #[cfg(unix)]
    #[test]
    fn install_replaces_a_dangling_skill_directory_link_with_force() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        symlink(directory.path().join("missing"), &skill_directory)
            .expect("creates the directory link");

        let error = install_all(&root, false).expect_err("refuses");
        assert!(matches!(error, Error::SkillUnexpected { .. }));
        assert!(
            fs::symlink_metadata(&skill_directory)
                .expect("reads the link")
                .file_type()
                .is_symlink(),
            "a refused install changed the link"
        );

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        let metadata = fs::symlink_metadata(&skill_directory).expect("reads the directory");
        assert!(metadata.is_dir());
        assert!(!metadata.file_type().is_symlink());
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn install_replaces_a_file_at_the_skill_directory_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        fs::write(&skill_directory, "not a directory")
            .expect("writes a file at the directory path");

        let error = install_all(&root, false).expect_err("refuses");
        assert!(matches!(error, Error::SkillUnexpected { .. }));
        assert!(skill_directory.is_file());

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert!(skill_directory.is_dir());
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().stub()
        );
    }

    #[test]
    fn write_skill_reports_a_directory_that_cannot_be_created() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skills_directory = root.join(SKILLS_DIRECTORY);
        fs::create_dir_all(&root).expect("creates the store");
        fs::write(&skills_directory, "not a directory").expect("writes a file at the skills path");

        let path = skills_directory.join(workbay().name).join(SKILL_FILE_NAME);
        let error = write_skill(&path, workbay()).expect_err("fails");

        assert!(matches!(error, Error::WriteSkill { .. }));
    }

    #[test]
    fn write_skill_removes_a_temporary_file_when_replacing_fails() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let path = skill_path_in(&root);
        fs::create_dir_all(&path).expect("creates a directory at the skill path");
        fs::write(path.join("notes.md"), "notes").expect("writes a file beside the path");

        let error = write_skill(&path, workbay()).expect_err("fails");

        assert!(matches!(error, Error::WriteSkill { .. }));
        assert!(!path.with_file_name(SKILL_TEMP_FILE_NAME).exists());
        assert!(path.join("notes.md").is_file());
    }

    #[test]
    fn install_leaves_no_temporary_file() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");

        install_all(&root, false).expect("installs");

        assert!(
            !skill_path_in(&root)
                .with_file_name(SKILL_TEMP_FILE_NAME)
                .exists()
        );
    }

    #[cfg(unix)]
    #[test]
    fn install_writes_through_a_symlinked_skill_file() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let target = directory.path().join("dotfiles").join(SKILL_FILE_NAME);
        fs::create_dir_all(target.parent().expect("has a parent"))
            .expect("creates the target directory");
        fs::write(&target, "different").expect("writes the target");

        let path = skill_path_in(&root);
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("creates the skill directory");
        symlink(&target, &path).expect("creates the symlink");

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert_eq!(
            fs::read_to_string(&target).expect("reads the target"),
            workbay().stub()
        );
        assert!(
            fs::symlink_metadata(&path)
                .expect("reads the link")
                .file_type()
                .is_symlink()
        );
    }

    #[cfg(unix)]
    #[test]
    fn remove_unlinks_a_symlinked_skill_file_and_keeps_its_target() {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let target = directory.path().join("dotfiles").join(SKILL_FILE_NAME);
        fs::create_dir_all(target.parent().expect("has a parent"))
            .expect("creates the target directory");
        fs::write(&target, workbay().stub()).expect("writes the target");

        let path = skill_path_in(&root);
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("creates the skill directory");
        symlink(&target, &path).expect("creates the symlink");

        let removed = remove_all(&root, false).expect("removes");

        assert!(removed[0].removed);
        assert!(
            fs::symlink_metadata(&path).is_err(),
            "the installed link is still there"
        );
        assert_eq!(
            fs::read_to_string(&target).expect("reads the target"),
            workbay().stub()
        );
    }

    #[test]
    fn stale_skill_warnings_are_quiet_without_an_installed_skill() {
        let directory = TempDir::new().expect("temp dir");

        assert!(stale_skill_warnings(home(&directory)).is_empty());
    }

    #[test]
    fn stale_skill_warnings_report_every_installed_stub() {
        let directory = TempDir::new().expect("temp dir");
        let store = directory.path().join(".agents");
        let skills: Vec<&Skill> = Skill::stubbed().collect();
        for skill in &skills {
            let path = skill_path(&store, skill);
            fs::create_dir_all(path.parent().expect("has a parent"))
                .expect("creates the skill directory");
            let content = skill.stub().replace(
                &format!("version: \"{}\"", skill.revision()),
                "version: \"0\"",
            );
            fs::write(path, content).expect("writes the skill");
        }

        let warnings = stale_skill_warnings(home(&directory));

        assert_eq!(warnings.len(), skills.len());
        for (warning, skill) in warnings.iter().zip(skills) {
            assert!(warning.contains(skill.name), "{warning}");
            assert!(warning.contains("revision 0"), "{warning}");
        }
    }

    #[test]
    fn stale_skill_warning_reports_an_older_revision() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), &with_revision("0"));

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("revision 0"), "{warning}");
        assert!(
            warning.contains(&format!("revision {}", workbay().revision())),
            "{warning}"
        );
        assert!(warning.contains(env!("CARGO_PKG_VERSION")), "{warning}");
        assert!(warning.contains("older"), "{warning}");
        assert!(warning.contains("bay skills update"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_a_newer_revision() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), &with_revision("9"));

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("revision 9"), "{warning}");
        assert!(warning.contains("newer"), "{warning}");
        assert!(warning.contains("newer version of bay"), "{warning}");
        assert!(warning.contains("bay skills update --force"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_a_file_that_is_not_utf8() {
        let directory = TempDir::new().expect("temp dir");
        write_bytes(&directory.path().join(".agents"), &[0xff, 0xfe, 0x00]);

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("could not be read"), "{warning}");
        assert!(warning.contains("bay skills install --force"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_every_unrecognised_stub() {
        let cases = [
            ("different".to_owned(), "no readable frontmatter"),
            (
                "---\nname: \"other\"\ndescription: \"Another skill\"\nmetadata:\n  version: \"1\"\n---\n"
                    .to_owned(),
                "names the skill",
            ),
            (
                "---\nname: \"workbay\"\ndescription: \"A workbay skill\"\n---\n".to_owned(),
                "records no revision",
            ),
            (with_revision("one"), "not an integer"),
            (
                format!("{}\nCustom note\n", workbay().stub()),
                "differs from the stub",
            ),
        ];

        for (content, expected) in cases {
            let directory = TempDir::new().expect("temp dir");
            write_installed(&directory.path().join(".agents"), &content);

            let warnings = stale_skill_warnings(home(&directory));
            let warning = warnings.first().expect("warns");

            assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
            assert!(warning.contains("unrecognised"), "{warning}");
            assert!(warning.contains(expected), "{warning}");
            assert!(warning.contains("bay skills install --force"), "{warning}");
        }
    }

    #[test]
    fn stale_skill_warning_is_quiet_for_the_current_stub() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), workbay().stub());

        assert!(stale_skill_warnings(home(&directory)).is_empty());
    }

    #[test]
    fn skill_root_expands_a_tilde() {
        let temp = TempDir::new().expect("temp dir");
        let home = Some(temp.path().as_os_str().to_owned());

        for directory in [None, Some(PathBuf::from("~/.agents"))] {
            let root = skill_root(directory, home.clone()).expect("resolves");
            assert_eq!(root, temp.path().join(".agents"));
        }
    }

    #[test]
    fn skill_root_rejects_a_relative_directory() {
        let error = skill_root(Some(PathBuf::from("store")), None).expect_err("rejects");

        assert!(matches!(
            error,
            Error::SettingPathNotAbsolute {
                setting: "--dir",
                ..
            }
        ));
    }

    #[test]
    fn skill_root_requires_home_for_the_default() {
        let error = skill_root(None, None).expect_err("rejects");

        assert!(matches!(
            error,
            Error::NoHomeForSetting {
                setting: "the skill store"
            }
        ));
    }
}
