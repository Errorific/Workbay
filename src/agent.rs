//! Agent guidance: the instructions seeded into a bay and the skills bundled
//! with the binary.
mod skills;

use std::borrow::Cow;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::bay::abbreviate_home;
use crate::error::Error;

pub use skills::{install_all, remove_all, skill_root, stale_skill_warnings, status, update_all};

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

#[cfg(test)]
mod tests;
