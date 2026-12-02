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
#[derive(Debug)]
pub struct Skill {
    /// The skill's name, which is also its directory name.
    pub name: &'static str,
    /// The whole `SKILL.md`, frontmatter included.
    pub content: &'static str,
}

const BUNDLED: &[Skill] = &[
    Skill {
        name: "workbay",
        content: include_str!("../skills/workbay/SKILL.md"),
    },
    Skill {
        name: "working-in-a-bay",
        content: include_str!("../skills/working-in-a-bay/SKILL.md"),
    },
];

impl Skill {
    /// Every skill bundled into the binary.
    pub fn all() -> &'static [Skill] {
        BUNDLED
    }

    /// Finds a bundled skill by name.
    pub fn find(name: &str) -> Option<&'static Skill> {
        BUNDLED.iter().find(|skill| skill.name == name)
    }

    /// The skill's description, which tells an agent when to load it.
    pub fn description(&self) -> String {
        self.frontmatter().description.into_owned()
    }

    /// The skill's own version, independent of the `bay` version.
    pub fn version(&self) -> String {
        self.frontmatter()
            .version
            .expect("bundled skills record a version")
            .into_owned()
    }

    fn parsed_version(&self) -> SkillVersion {
        SkillVersion::parse(&self.version()).expect("bundled skills record a numeric version")
    }

    fn frontmatter(&self) -> Frontmatter<'static> {
        Frontmatter::parse(self.content)
            .unwrap_or_else(|| panic!("bundled skill {} has unreadable frontmatter", self.name))
    }

    /// Renders the skill as JSON, including its content.
    pub fn to_json(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            version: String,
            description: String,
            content: &'a str,
        }

        let view = View {
            name: self.name,
            version: self.version(),
            description: self.description(),
            content: self.content,
        };

        Ok(serde_json::to_string_pretty(&view)?)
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
    /// bundled skills use.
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

/// A skill's version, compared as numeric dot-separated components.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct SkillVersion {
    components: Vec<u64>,
}

impl SkillVersion {
    /// Parses a numeric, dot-separated version such as `2026.11.30`.
    fn parse(value: &str) -> Option<Self> {
        let components = value
            .split('.')
            .map(|component| component.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()?;

        if components.is_empty() {
            None
        } else {
            Some(Self { components })
        }
    }
}

/// A bundled skill and whether it is installed in a skill store.
#[derive(Debug)]
pub struct Listing {
    skill: &'static Skill,
    installed: Option<InstalledState>,
}

#[derive(Debug)]
struct InstalledState {
    path: PathBuf,
    version: Option<String>,
    readable: bool,
    matches: bool,
    current: bool,
}

impl Listing {
    /// Renders the listing for a person.
    pub fn describe(&self, root: &Path, home: Option<OsString>) -> String {
        let mut out = format!("{} {}", self.skill.name, self.skill.version());
        out.push_str(&format!("\n  {}", self.skill.description()));
        let store = abbreviate_home(root, home.clone());

        match &self.installed {
            Some(installed) => {
                out.push_str(&format!(
                    "\n  installed at {}",
                    abbreviate_home(&installed.path, home)
                ));
                if !installed.readable {
                    out.push_str(&format!(
                        " (no readable frontmatter; run bay skills install --dir {store} --force)"
                    ));
                } else if !installed.matches {
                    out.push_str(&format!(
                        " (not the {} skill; run bay skills install --dir {store} --force)",
                        self.skill.name
                    ));
                } else if installed.current {
                    out.push_str(&format!(" (version {})", self.skill.version()));
                } else {
                    out.push_str(&format!(
                        " ({})",
                        describe_installed_version(installed, self.skill, &store)
                    ));
                }
            }
            None => out.push_str(&format!("\n  not installed under {store}")),
        }

        out
    }

    /// Renders the listings as JSON.
    pub fn to_json(list: &[Listing]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View {
            name: String,
            version: String,
            description: String,
            installed: Option<InstalledView>,
        }

        #[derive(Serialize)]
        struct InstalledView {
            path: String,
            version: Option<String>,
            matches: bool,
            current: bool,
        }

        let views: Vec<View> = list
            .iter()
            .map(|listing| View {
                name: listing.skill.name.to_owned(),
                version: listing.skill.version(),
                description: listing.skill.description(),
                installed: listing.installed.as_ref().map(|installed| InstalledView {
                    path: installed.path.to_string_lossy().into_owned(),
                    version: installed.version.clone(),
                    matches: installed.matches,
                    current: installed.current,
                }),
            })
            .collect();

        Ok(serde_json::to_string_pretty(&views)?)
    }
}

/// Describes an installed skill whose content differs from the bundled one.
fn describe_installed_version(installed: &InstalledState, skill: &Skill, store: &str) -> String {
    let Some(version) = installed.version.as_deref() else {
        return format!("version unknown; run bay skills update --dir {store}");
    };

    let bundled = skill.parsed_version();
    match SkillVersion::parse(version) {
        Some(installed_version) if installed_version > bundled => format!(
            "version {version}, newer than the bundled version; run bay skills update --dir {store} --force to downgrade"
        ),
        Some(installed_version) if installed_version < bundled => {
            format!("version {version}; run bay skills update --dir {store}")
        }
        Some(_) => format!(
            "version {version}, differs from the bundled copy; run bay skills update --dir {store}"
        ),
        None => format!(
            "version {version}, which bay cannot compare; run bay skills update --dir {store}"
        ),
    }
}

/// A skill that `bay skills install` wrote or found already installed.
#[derive(Debug)]
pub struct Installed {
    name: String,
    version: String,
    path: PathBuf,
    changed: bool,
}

impl Installed {
    /// Renders the installation for a person.
    pub fn describe(&self, home: Option<OsString>) -> String {
        let path = abbreviate_home(&self.path, home);
        if self.changed {
            format!("✓ Installed {} skill {} to {path}", self.name, self.version)
        } else {
            format!(
                "✓ {} skill {} is already installed at {path}",
                self.name, self.version
            )
        }
    }

    /// Renders the installations as JSON.
    pub fn to_json(items: &[Installed]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            version: &'a str,
            path: String,
            changed: bool,
        }

        let views: Vec<View> = items
            .iter()
            .map(|item| View {
                name: &item.name,
                version: &item.version,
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
    version: String,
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
            format!("✓ Updated {} skill {} at {path}", self.name, self.version)
        } else {
            format!(
                "✓ {} skill {} is already installed at {path}",
                self.name, self.version
            )
        }
    }

    /// Renders the updates as JSON.
    pub fn to_json(items: &[Updated]) -> Result<String, Error> {
        #[derive(Serialize)]
        struct View<'a> {
            name: &'a str,
            version: &'a str,
            path: String,
            installed: bool,
            changed: bool,
        }

        let views: Vec<View> = items
            .iter()
            .map(|item| View {
                name: &item.name,
                version: &item.version,
                path: item.path.to_string_lossy().into_owned(),
                installed: item.installed,
                changed: item.changed,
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

/// Lists every bundled skill and its installed state under `root`.
pub fn list(root: &Path) -> Result<Vec<Listing>, Error> {
    Skill::all()
        .iter()
        .map(|skill| {
            let path = skill_path(root, skill);
            let installed = match fs::read_to_string(&path) {
                Ok(content) => {
                    let frontmatter = Frontmatter::parse(&content);
                    let readable = frontmatter.is_some();
                    let version = frontmatter
                        .as_ref()
                        .and_then(|frontmatter| frontmatter.version.as_ref())
                        .map(ToString::to_string);
                    let matches = frontmatter
                        .as_ref()
                        .is_some_and(|frontmatter| frontmatter.name.as_ref() == skill.name);
                    let current = matches && content == skill.content;
                    Some(InstalledState {
                        path,
                        version,
                        readable,
                        matches,
                        current,
                    })
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => None,
                Err(source) => return Err(Error::ReadSkill { path, source }),
            };

            Ok(Listing { skill, installed })
        })
        .collect()
}

/// Installs every bundled skill under `root`.
pub fn install_all(root: &Path, force: bool) -> Result<Vec<Installed>, Error> {
    Skill::all()
        .iter()
        .map(|skill| install(skill, root, force))
        .collect()
}

fn install(skill: &Skill, root: &Path, force: bool) -> Result<Installed, Error> {
    let path = skill_path(root, skill);
    let changed = match fs::read_to_string(&path) {
        Ok(existing) if existing == skill.content => false,
        Ok(_) if !force => {
            return Err(Error::SkillExists {
                path,
                directory: root.to_path_buf(),
            });
        }
        Ok(_) => {
            write_skill(&path, skill)?;
            true
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            write_skill(&path, skill)?;
            true
        }
        Err(source) => return Err(Error::ReadSkill { path, source }),
    };

    Ok(Installed {
        name: skill.name.to_owned(),
        version: skill.version(),
        path,
        changed,
    })
}

/// Updates every bundled skill already installed under `root`.
pub fn update_all(root: &Path, force: bool) -> Result<Vec<Updated>, Error> {
    Skill::all()
        .iter()
        .map(|skill| update(skill, root, force))
        .collect()
}

fn update(skill: &Skill, root: &Path, force: bool) -> Result<Updated, Error> {
    let path = skill_path(root, skill);
    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(Updated {
                name: skill.name.to_owned(),
                version: skill.version(),
                path,
                installed: false,
                changed: false,
            });
        }
        Err(source) => return Err(Error::ReadSkill { path, source }),
    };

    let Some(frontmatter) = Frontmatter::parse(&content) else {
        return Err(Error::SkillUnreadableFrontmatter {
            path,
            directory: root.to_path_buf(),
        });
    };

    if frontmatter.name.as_ref() != skill.name {
        return Err(Error::SkillMismatch {
            path,
            directory: root.to_path_buf(),
            name: skill.name,
        });
    }

    if !force
        && let Some(installed) = frontmatter.version.as_deref()
        && let Some(installed_version) = SkillVersion::parse(installed)
        && installed_version > skill.parsed_version()
    {
        return Err(Error::SkillDowngrade {
            path,
            directory: root.to_path_buf(),
            name: skill.name,
            installed: installed.to_owned(),
            bundled: skill.version(),
        });
    }

    let changed = content != skill.content;
    if changed {
        write_skill(&path, skill)?;
    }

    Ok(Updated {
        name: skill.name.to_owned(),
        version: skill.version(),
        path,
        installed: true,
        changed,
    })
}

fn write_skill(path: &Path, skill: &Skill) -> Result<(), Error> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(|source| Error::WriteSkill {
            path: path.to_path_buf(),
            source,
        })?;
    }

    let write_error = |source| Error::WriteSkill {
        path: path.to_path_buf(),
        source,
    };

    // A symlinked skill file is written through the link, so a store managed by
    // a dotfile tool keeps its link. Regular files are replaced atomically.
    let is_symlink = fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false);
    if is_symlink {
        return fs::write(path, skill.content).map_err(write_error);
    }

    let temp = path.with_file_name(SKILL_TEMP_FILE_NAME);
    let result = write_replacing(&temp, path, skill.content);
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

/// Describes every installed skill that differs from the bundled copy.
///
/// Returns nothing when no skill is installed or every installed skill matches
/// the bundled content. A missing skill is not stale: a bay's instructions can
/// still load it with `bay skills get`.
pub fn stale_skill_warnings(home: Option<OsString>) -> Vec<String> {
    let Ok(root) = skill_root(None, home.clone()) else {
        return Vec::new();
    };

    Skill::all()
        .iter()
        .filter_map(|skill| stale_warning(skill, &root, home.clone()))
        .collect()
}

/// Describes one installed skill that differs from the bundled copy.
fn stale_warning(skill: &Skill, root: &Path, home: Option<OsString>) -> Option<String> {
    let path = skill_path(root, skill);

    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return None,
        Err(_) => {
            return Some(format!(
                "the installed {} skill at {} could not be read; run bay skills install --force to replace it",
                skill.name,
                abbreviate_home(&path, home)
            ));
        }
    };

    if content == skill.content {
        return None;
    }

    let Some(frontmatter) = Frontmatter::parse(&content) else {
        return Some(format!(
            "the installed {} skill at {} has no readable frontmatter; run bay skills install --force to replace it",
            skill.name,
            abbreviate_home(&path, home)
        ));
    };

    if frontmatter.name.as_ref() != skill.name {
        return Some(format!(
            "the installed skill at {} is not the {} skill; run bay skills install --force to replace it",
            abbreviate_home(&path, home),
            skill.name
        ));
    }

    let bundled = skill.version();
    let Some(installed) = frontmatter.version.as_deref() else {
        return Some(format!(
            "the installed {} skill at {} records no version; the bundled version is {bundled} (bay {}). Run bay skills update to refresh it",
            skill.name,
            abbreviate_home(&path, home),
            bay_version()
        ));
    };

    let bundled_version = skill.parsed_version();
    let message = match SkillVersion::parse(installed) {
        Some(installed_version) if installed_version > bundled_version => format!(
            "the installed {} skill is version {installed}, newer than the version {bundled} bundled with bay {}. It was installed by a newer version of bay. Run bay skills update --force to downgrade it",
            skill.name,
            bay_version()
        ),
        Some(installed_version) if installed_version < bundled_version => format!(
            "the installed {} skill is version {installed}, older than the version {bundled} bundled with bay {}. Run bay skills update to refresh it",
            skill.name,
            bay_version()
        ),
        Some(_) => format!(
            "the installed {} skill is version {installed}, but differs from the version {bundled} bundled with bay {}. Run bay skills update to refresh it",
            skill.name,
            bay_version()
        ),
        None => format!(
            "the installed {} skill records version {installed}, which bay cannot compare with the version {bundled} bundled with bay {}. Run bay skills update to refresh it",
            skill.name,
            bay_version()
        ),
    };

    Some(message)
}

/// The version of the running binary.
fn bay_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn workbay() -> &'static Skill {
        Skill::find("workbay").expect("the workbay skill is bundled")
    }

    fn home(directory: &TempDir) -> Option<OsString> {
        Some(directory.path().as_os_str().to_owned())
    }

    fn skill_path_in(root: &Path) -> PathBuf {
        root.join(SKILLS_DIRECTORY)
            .join(workbay().name)
            .join(SKILL_FILE_NAME)
    }

    fn write_installed(root: &Path, content: &str) {
        let path = skill_path_in(root);
        fs::create_dir_all(path.parent().expect("has a parent")).expect("creates the directory");
        fs::write(path, content).expect("writes the skill");
    }

    fn with_version(version: &str) -> String {
        workbay().content.replace(
            &format!("version: \"{}\"", workbay().version()),
            &format!("version: \"{version}\""),
        )
    }

    fn installed_state(
        version: Option<&str>,
        readable: bool,
        matches: bool,
        current: bool,
    ) -> InstalledState {
        InstalledState {
            path: PathBuf::from("/store/skills/workbay/SKILL.md"),
            version: version.map(ToString::to_string),
            readable,
            matches,
            current,
        }
    }

    #[test]
    fn instructions_point_at_the_bundled_skill() {
        let text = instructions();

        assert!(text.contains("bay skills get working-in-a-bay"));
        assert!(text.contains("bay skills get workbay"));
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
    fn bundled_skills_have_matching_frontmatter() {
        for skill in Skill::all() {
            let frontmatter = skill.frontmatter();

            assert_eq!(frontmatter.name.as_ref(), skill.name);
            assert!(!frontmatter.description.trim().is_empty());
            assert!(frontmatter.version.is_some());
        }
    }

    #[test]
    fn bundled_skills_record_a_parseable_version() {
        for skill in Skill::all() {
            assert!(
                SkillVersion::parse(&skill.version()).is_some(),
                "{} records a non-numeric version",
                skill.name
            );
        }
    }

    #[test]
    fn skill_versions_compare_numerically() {
        let version = |value: &str| SkillVersion::parse(value).expect("parses");

        assert!(version("2026.11.3") < version("2026.11.30"));
        assert!(version("2026.11.30") < version("2026.11.30.1"));
        assert!(version("2026.09.30") < version("2026.10.01"));
        assert_eq!(version("2026.11.30"), version("2026.11.30"));

        // A date with a release time sorts after the same date without one.
        assert!(version("2026.12.02") < version("2026.12.02.0905"));
        assert!(version("2026.12.02.0905") < version("2026.12.02.1435"));
        assert!(version("2026.12.02.1435") < version("2026.12.03"));
    }

    #[test]
    fn skill_version_rejects_non_numeric_values() {
        for value in ["", "2026..30", "2026.11.x", "v2026.11.30", "2026.11.30-1"] {
            assert!(SkillVersion::parse(value).is_none(), "{value} parsed");
        }
    }

    #[test]
    fn frontmatter_reads_quoted_values() {
        let frontmatter = Frontmatter::parse(
            "---\nname: \"demo\"\ndescription: \"A demo: with a colon\"\nmetadata:\n  version: \"1.2.3\"\n---\nbody\n",
        )
        .expect("parses");

        assert_eq!(frontmatter.name.as_ref(), "demo");
        assert_eq!(frontmatter.description.as_ref(), "A demo: with a colon");
        assert_eq!(frontmatter.version.as_deref(), Some("1.2.3"));
    }

    #[test]
    fn frontmatter_reads_crlf_and_comments() {
        let frontmatter = Frontmatter::parse(
            "---\r\nname: \"demo\"\r\ndescription: \"A demo\"\r\n# a comment\r\nmetadata:\r\n  version: \"2026.11.30\"\r\n---\r\nbody\r\n",
        )
        .expect("parses");

        assert_eq!(frontmatter.name.as_ref(), "demo");
        assert_eq!(frontmatter.description.as_ref(), "A demo");
        assert_eq!(frontmatter.version.as_deref(), Some("2026.11.30"));
    }

    #[test]
    fn frontmatter_requires_a_name_and_description() {
        assert!(Frontmatter::parse("no frontmatter").is_none());
        assert!(Frontmatter::parse("---\nname: \"demo\"\n---\n").is_none());
        assert!(Frontmatter::parse("---\ndescription: \"demo\"\n---\n").is_none());
    }

    #[test]
    fn install_writes_every_bundled_skill() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");

        let installed = install_all(&root, false).expect("installs");

        assert_eq!(installed.len(), Skill::all().len());
        for (installed, skill) in installed.iter().zip(Skill::all()) {
            assert!(installed.changed);
            assert_eq!(
                fs::read_to_string(skill_path(&root, skill)).expect("reads the skill"),
                skill.content
            );
        }
    }

    #[test]
    fn install_reports_an_identical_skill_as_unchanged() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        install_all(&root, false).expect("installs");

        let installed = install_all(&root, false).expect("installs again");

        assert!(installed.iter().all(|item| !item.changed));
    }

    #[test]
    fn install_refuses_to_replace_a_different_skill_without_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let error = install_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillExists { .. }));
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            "different"
        );
    }

    #[test]
    fn install_replaces_a_different_skill_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let installed = install_all(&root, true).expect("installs");

        assert!(installed[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().content
        );
    }

    #[test]
    fn update_refreshes_an_installed_skill() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_version("0.0.1"));

        let updated = update_all(&root, false).expect("updates");

        assert!(updated[0].installed);
        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().content
        );
    }

    #[test]
    fn update_reports_a_missing_skill_as_not_installed() {
        let directory = TempDir::new().expect("temp dir");

        let updated = update_all(directory.path(), false).expect("updates");

        assert!(updated.iter().all(|item| !item.installed));
        assert!(updated.iter().all(|item| !item.changed));
    }

    #[test]
    fn update_refuses_a_file_that_is_not_the_bundled_skill() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(
            &root,
            "---\nname: \"other\"\ndescription: \"Another skill\"\n---\n",
        );

        let error = update_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillMismatch { .. }));
    }

    #[test]
    fn update_refuses_unreadable_frontmatter() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let error = update_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillUnreadableFrontmatter { .. }));
    }

    #[test]
    fn update_refuses_to_downgrade_a_newer_skill() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let content = with_version("2099.01.01");
        write_installed(&root, &content);

        let error = update_all(&root, false).expect_err("refuses");

        assert!(matches!(error, Error::SkillDowngrade { .. }));
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            content
        );
    }

    #[test]
    fn update_downgrades_a_newer_skill_with_force() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_version("2099.01.01"));

        let updated = update_all(&root, true).expect("updates");

        assert!(updated[0].installed);
        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().content
        );
    }

    #[test]
    fn update_refreshes_a_skill_without_a_version() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(
            &root,
            "---\nname: \"workbay\"\ndescription: \"A workbay skill\"\n---\n",
        );

        let updated = update_all(&root, false).expect("updates");

        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().content
        );
    }

    #[test]
    fn update_refreshes_a_skill_with_an_unparseable_version() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, &with_version("banana"));

        let updated = update_all(&root, false).expect("updates");

        assert!(updated[0].changed);
        assert_eq!(
            fs::read_to_string(skill_path_in(&root)).expect("reads the skill"),
            workbay().content
        );
    }

    #[test]
    fn list_reports_the_installed_state() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");

        let absent = list(&root).expect("lists");
        assert!(absent[0].installed.is_none());

        write_installed(&root, &with_version("0.0.1"));
        let stale = list(&root).expect("lists");
        let installed = stale[0].installed.as_ref().expect("installed");
        assert!(installed.readable);
        assert!(installed.matches);
        assert_eq!(installed.version.as_deref(), Some("0.0.1"));
        assert!(!installed.current);

        write_installed(&root, workbay().content);
        let current = list(&root).expect("lists");
        let installed = current[0].installed.as_ref().expect("installed");
        assert!(installed.readable);
        assert_eq!(
            installed.version.as_deref(),
            Some(workbay().version().as_str())
        );
        assert!(installed.matches);
        assert!(installed.current);

        write_installed(
            &root,
            "---\nname: \"other\"\ndescription: \"Another skill\"\n---\n",
        );
        let other = list(&root).expect("lists");
        let installed = other[0].installed.as_ref().expect("installed");
        assert!(installed.readable);
        assert!(!installed.matches);
        assert!(!installed.current);
    }

    #[test]
    fn list_reports_content_drift_at_the_same_version() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let content = format!("{}\nCustom note\n", workbay().content);
        write_installed(&root, &content);

        let listed = list(&root).expect("lists");
        let installed = listed[0].installed.as_ref().expect("installed");

        assert!(installed.readable);
        assert!(installed.matches);
        assert_eq!(
            installed.version.as_deref(),
            Some(workbay().version().as_str())
        );
        assert!(!installed.current);
    }

    #[test]
    fn list_reports_unreadable_frontmatter() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        write_installed(&root, "different");

        let listed = list(&root).expect("lists");
        let installed = listed[0].installed.as_ref().expect("installed");

        assert!(!installed.readable);
        assert!(!installed.matches);
        assert!(!installed.current);
    }

    #[test]
    fn list_reports_a_skill_that_cannot_be_read() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        fs::create_dir_all(skill_path_in(&root)).expect("creates a directory");

        let error = list(&root).expect_err("fails");

        assert!(matches!(error, Error::ReadSkill { .. }));
    }

    #[test]
    fn update_reports_a_skill_that_cannot_be_read() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        fs::create_dir_all(skill_path_in(&root)).expect("creates a directory");

        let error = update_all(&root, false).expect_err("fails");

        assert!(matches!(error, Error::ReadSkill { .. }));
    }

    #[test]
    fn write_skill_reports_a_directory_that_cannot_be_created() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let skill_directory = root.join(SKILLS_DIRECTORY).join(workbay().name);
        fs::create_dir_all(skill_directory.parent().expect("has a parent"))
            .expect("creates the skills directory");
        fs::write(&skill_directory, "not a directory").expect("writes a file");

        let path = skill_directory.join(SKILL_FILE_NAME);
        let error = write_skill(&path, workbay()).expect_err("fails");

        assert!(matches!(error, Error::WriteSkill { .. }));
    }

    #[test]
    fn write_skill_removes_a_temporary_file_when_replacing_fails() {
        let directory = TempDir::new().expect("temp dir");
        let root = directory.path().join("store");
        let path = skill_path_in(&root);
        fs::create_dir_all(&path).expect("creates a directory at the skill path");

        let error = write_skill(&path, workbay()).expect_err("fails");

        assert!(matches!(error, Error::WriteSkill { .. }));
        assert!(!path.with_file_name(SKILL_TEMP_FILE_NAME).exists());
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
            workbay().content
        );
        assert!(
            fs::symlink_metadata(&path)
                .expect("reads the link")
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn stale_skill_warnings_are_quiet_without_an_installed_skill() {
        let directory = TempDir::new().expect("temp dir");

        assert!(stale_skill_warnings(home(&directory)).is_empty());
    }

    #[test]
    fn stale_skill_warnings_report_every_installed_skill() {
        let directory = TempDir::new().expect("temp dir");
        let store = directory.path().join(".agents");
        for skill in Skill::all() {
            let path = skill_path(&store, skill);
            fs::create_dir_all(path.parent().expect("has a parent"))
                .expect("creates the skill directory");
            let content = skill.content.replace(
                &format!("version: \"{}\"", skill.version()),
                "version: \"0.0.1\"",
            );
            fs::write(path, content).expect("writes the skill");
        }

        let warnings = stale_skill_warnings(home(&directory));

        assert_eq!(warnings.len(), Skill::all().len());
        for (warning, skill) in warnings.iter().zip(Skill::all()) {
            assert!(warning.contains(skill.name), "{warning}");
            assert!(warning.contains("version 0.0.1"), "{warning}");
        }
    }

    #[test]
    fn stale_skill_warning_reports_an_older_version() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), &with_version("0.0.1"));

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("version 0.0.1"), "{warning}");
        assert!(warning.contains(&workbay().version()), "{warning}");
        assert!(warning.contains(env!("CARGO_PKG_VERSION")), "{warning}");
        assert!(warning.contains("older"), "{warning}");
        assert!(warning.contains("bay skills update"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_a_newer_version() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(
            &directory.path().join(".agents"),
            &with_version("2099.01.01"),
        );

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("version 2099.01.01"), "{warning}");
        assert!(warning.contains(&workbay().version()), "{warning}");
        assert!(warning.contains("newer"), "{warning}");
        assert!(warning.contains("newer version of bay"), "{warning}");
        assert!(warning.contains("bay skills update --force"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_a_skill_that_cannot_be_read() {
        let directory = TempDir::new().expect("temp dir");
        fs::create_dir_all(skill_path_in(&directory.path().join(".agents")))
            .expect("creates a directory");

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("could not be read"), "{warning}");
        assert!(warning.contains("bay skills install --force"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_unreadable_frontmatter() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), "different");

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("no readable frontmatter"), "{warning}");
        assert!(warning.contains("bay skills install --force"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_a_foreign_name() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(
            &directory.path().join(".agents"),
            "---\nname: \"other\"\ndescription: \"Another skill\"\n---\n",
        );

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("not the workbay skill"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_a_missing_version() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(
            &directory.path().join(".agents"),
            "---\nname: \"workbay\"\ndescription: \"A workbay skill\"\n---\n",
        );

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("records no version"), "{warning}");
        assert!(warning.contains(&workbay().version()), "{warning}");
        assert!(warning.contains("bay skills update"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_an_unparseable_version() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), &with_version("banana"));

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("cannot compare"), "{warning}");
        assert!(warning.contains(&workbay().version()), "{warning}");
    }

    #[test]
    fn stale_skill_warning_reports_content_drift_at_the_same_version() {
        let directory = TempDir::new().expect("temp dir");
        let content = format!("{}\nCustom note\n", workbay().content);
        write_installed(&directory.path().join(".agents"), &content);

        let warnings = stale_skill_warnings(home(&directory));
        let warning = warnings.first().expect("warns");

        assert_eq!(warnings.len(), 1, "unexpected warnings: {warnings:?}");
        assert!(warning.contains("differs"), "{warning}");
        assert!(warning.contains(&workbay().version()), "{warning}");
        assert!(warning.contains("bay skills update"), "{warning}");
    }

    #[test]
    fn stale_skill_warning_is_quiet_for_the_current_version() {
        let directory = TempDir::new().expect("temp dir");
        write_installed(&directory.path().join(".agents"), workbay().content);

        assert!(stale_skill_warnings(home(&directory)).is_empty());
    }

    #[test]
    fn listing_describes_a_current_skill_with_its_store() {
        let version = workbay().version();
        let listing = Listing {
            skill: workbay(),
            installed: Some(installed_state(Some(&version), true, true, true)),
        };

        let described = listing.describe(Path::new("/store"), None);

        assert!(described.contains(&format!("workbay {version}")));
        assert!(described.contains(&format!("(version {version})")));
    }

    #[test]
    fn listing_describes_a_stale_skill_with_the_store() {
        let listing = Listing {
            skill: workbay(),
            installed: Some(installed_state(Some("0.0.1"), true, true, false)),
        };

        let described = listing.describe(Path::new("/store"), None);

        assert!(described.contains("version 0.0.1"), "{described}");
        assert!(
            described.contains("bay skills update --dir /store"),
            "{described}"
        );
    }

    #[test]
    fn listing_describes_a_newer_skill() {
        let listing = Listing {
            skill: workbay(),
            installed: Some(installed_state(Some("2099.01.01"), true, true, false)),
        };

        let described = listing.describe(Path::new("/store"), None);

        assert!(
            described.contains("newer than the bundled version"),
            "{described}"
        );
        assert!(
            described.contains("bay skills update --dir /store --force"),
            "{described}"
        );
    }

    #[test]
    fn listing_describes_a_foreign_skill() {
        let version = workbay().version();
        let listing = Listing {
            skill: workbay(),
            installed: Some(installed_state(Some(&version), true, false, false)),
        };

        let described = listing.describe(Path::new("/store"), None);

        assert!(described.contains("not the workbay skill"), "{described}");
        assert!(
            described.contains("bay skills install --dir /store --force"),
            "{described}"
        );
    }

    #[test]
    fn listing_describes_unreadable_frontmatter() {
        let listing = Listing {
            skill: workbay(),
            installed: Some(installed_state(None, false, false, false)),
        };

        let described = listing.describe(Path::new("/store"), None);

        assert!(described.contains("no readable frontmatter"), "{described}");
        assert!(
            described.contains("bay skills install --dir /store --force"),
            "{described}"
        );
    }

    #[test]
    fn listing_describes_a_skill_without_a_version() {
        let listing = Listing {
            skill: workbay(),
            installed: Some(installed_state(None, true, true, false)),
        };

        let described = listing.describe(Path::new("/store"), None);

        assert!(described.contains("version unknown"), "{described}");
        assert!(
            described.contains("bay skills update --dir /store"),
            "{described}"
        );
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
