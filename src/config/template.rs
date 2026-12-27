use toml::Table;

use crate::error::Error;

use super::Setting;

/// The comment block that opens every configuration file bay writes.
const HEADER: &str = "\
# Workbay user configuration.
#
# bay reads this file from $XDG_CONFIG_HOME/workbay/config.toml, falling back
# to ~/.config/workbay/config.toml when XDG_CONFIG_HOME is unset or is not an
# absolute path.
#
# Every setting is optional. A missing file, or a missing setting within it,
# means bay uses its default. Settings are added here as features land.
#
";

/// The comment that introduces settings a running version of bay does not
/// know, which `bay config update` carries forward.
const UNKNOWN_HEADER: &str = "\
# Settings this version of bay does not recognise. bay config update keeps
# them so a newer setting is not lost.
";

/// The documentation and commented example for one setting in a configuration
/// file.
struct Section {
    setting: Setting,
    doc: &'static str,
    example: &'static str,
}

/// Every documented setting, in the order the template lists them.
const SECTIONS: [Section; 10] = [
    Section {
        setting: Setting::WorkbaysRoot,
        doc: "\
# The directory that holds bays. Defaults to ~/workbays. A leading ~ expands to
# the home directory; relative paths are rejected.
",
        example: "# workbays_root = \"~/workbays\"\n",
    },
    Section {
        setting: Setting::ArchiveRetentionDays,
        doc: "\
# How many days bay prune keeps archived bays. Defaults to 30. It must be a
# positive whole number; --days overrides it for one run.
",
        example: "# archive_retention_days = 30\n",
    },
    Section {
        setting: Setting::LibraryUpdateThreads,
        doc: "\
# How many projects bay libraries update refreshes at once. Defaults to 5. It
# must be a positive whole number; --threads overrides it for one run.
",
        example: "# library_update_threads = 5\n",
    },
    Section {
        setting: Setting::LibraryUpdateFailureThreshold,
        doc: "\
# How many failed projects bay libraries update allows before it stops starting
# new projects. Defaults to 4. It must be a positive whole number;
# --continue-on-failure disables the abort for one run.
",
        example: "# library_update_failure_threshold = 4\n",
    },
    Section {
        setting: Setting::CdAfterCreate,
        doc: "\
# Whether bay create moves the shell into the new bay, which needs the shell
# integration. Defaults to false, so the shell stays where it is. --cd and
# --no-cd override it for one run.
",
        example: "# cd_after_create = true\n",
    },
    Section {
        setting: Setting::CdAfterRestore,
        doc: "\
# Whether bay restore moves the shell into the restored bay, which needs the
# shell integration. Defaults to false, so a shell somewhere else stays where it
# is. A shell whose working directory is inside the archive entry follows the
# bay whether this is set or not, because the entry is renamed away. --cd and
# --no-cd override it for one run.
",
        example: "# cd_after_restore = true\n",
    },
    Section {
        setting: Setting::CdAfterClose,
        doc: "\
# Whether bay close moves the shell out of a bay it archived from under the
# shell, which needs the shell integration. Defaults to true, so a shell left
# holding the archived bay is taken to cd_after_close_target. Setting it, rather
# than leaving the default in place, also makes the command warn when the shell
# cannot be moved. --cd and --no-cd override it for one run.
",
        example: "# cd_after_close = false\n",
    },
    Section {
        setting: Setting::CdAfterCloseTarget,
        doc: "\
# The directory bay close moves the shell into when the bay it archived held the
# working directory. Defaults to ~, the home directory. A leading ~ expands to
# the home directory; relative paths are rejected.
",
        example: "# cd_after_close_target = \"~/scratch\"\n",
    },
    Section {
        setting: Setting::CheckInstalledSkills,
        doc: "\
# Whether bay create checks the skill stubs installed in ~/.agents and warns
# about each one that is not the stub bay bundles. Defaults to true, so a
# skill installed by another version is reported. It governs only that
# automatic check: bay skills list, status, get, install, update, and remove
# read and write the store whether it is set or not, because each of them was
# asked for directly.
",
        example: "# check_installed_skills = false\n",
    },
    Section {
        setting: Setting::ProjectLibrary,
        doc: "\
# Directories searched when bay add is given a project name instead of a URL,
# listed by bay projects, and refreshed by bay libraries update. Entries are
# searched in the order written and only their immediate children are
# considered, so a project is found at <path>/<name>. A leading ~ expands to the
# home directory; relative paths are rejected. Defaults to nowhere.
",
        example: "# [[project_library]]\n# path = \"~/src\"\n",
    },
];

/// Renders a configuration file from the current template.
///
/// Every setting present in `configured` is written as an active line in its
/// documented place, replacing the commented example. Settings the template
/// does not know are kept after the documented scalar settings and before any
/// `project_library` tables, so top-level unknown settings stay top-level.
/// When `configured` is empty the result is the starter file `bay config init`
/// writes.
pub(super) fn render(configured: &mut Table) -> Result<String, Error> {
    let mut values: Vec<Option<toml::Value>> = SECTIONS
        .iter()
        .map(|section| configured.remove(section.setting.name()))
        .collect();
    let libraries_have_entries = SECTIONS
        .iter()
        .position(|section| section.setting == Setting::ProjectLibrary)
        .and_then(|index| values[index].as_ref())
        .and_then(toml::Value::as_array)
        .is_some_and(|entries| !entries.is_empty());

    let mut out = String::from(HEADER);
    let mut unknown_written = false;

    for (index, section) in SECTIONS.iter().enumerate() {
        if libraries_have_entries && section.setting == Setting::ProjectLibrary {
            write_unknown(&mut out, configured, false)?;
            unknown_written = true;
        }

        out.push_str(section.doc);
        match values[index].take() {
            Some(value) => out.push_str(&render_setting(section.setting.name(), value)?),
            None => out.push_str(section.example),
        }
        if index + 1 < SECTIONS.len() {
            out.push_str("#\n");
        }
    }

    if !unknown_written {
        write_unknown(&mut out, configured, true)?;
    }

    toml::from_str::<Table>(&out).map_err(|source| Error::RenderedConfigInvalid { source })?;
    Ok(out)
}

/// Writes the unknown settings block.
///
/// `at_end` places it after the last section, with a blank line before it.
/// Before `project_library` tables it follows the preceding section separator
/// and leaves a blank line before the next section.
fn write_unknown(out: &mut String, configured: &Table, at_end: bool) -> Result<(), Error> {
    if configured.is_empty() {
        return Ok(());
    }

    if at_end {
        out.push('\n');
    }
    out.push_str(UNKNOWN_HEADER);
    let unknown = toml::to_string(configured).map_err(|source| Error::RenderConfig { source })?;
    out.push_str(&unknown);
    if !at_end {
        out.push('\n');
    }

    Ok(())
}

/// Every setting the template documents, in template order.
#[cfg(test)]
pub(super) fn documented_settings() -> impl Iterator<Item = Setting> {
    SECTIONS.iter().map(|section| section.setting)
}

/// Renders one setting in the syntax a configuration file uses for it.
fn render_setting(name: &str, value: toml::Value) -> Result<String, Error> {
    let mut table = Table::new();
    table.insert(name.to_owned(), value);

    toml::to_string(&table).map_err(|source| Error::RenderConfig { source })
}
