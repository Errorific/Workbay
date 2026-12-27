use std::env;
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;

use jiff::Timestamp;

use crate::error::Error;
use crate::{agent, bay, completion, config, library, manifest, repo};

use super::cli::{ConfigCommand, LibrariesCommand, ShellCommand, SkillsCommand};

use super::{
    direct_shell, follow_the_restored_bay, leave_the_archive, read_stdin, target, warn_manifest,
    warn_not_moved,
};

/// What `bay add` was given: a repository URL or the name of a project in a
/// project library.
enum AddTarget {
    Url(repo::Repo),
    Name(library::Name),
}

impl AddTarget {
    /// Reads a value as a URL when it is written as one, and as a project name
    /// otherwise.
    fn parse(value: &str) -> Result<Self, Error> {
        if repo::looks_like_url(value) {
            Ok(Self::Url(repo::Repo::parse(value)?))
        } else {
            Ok(Self::Name(library::Name::parse(value)?))
        }
    }
}

/// Runs `bay create`.
pub(super) fn create_bay(
    slug: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    cd: bool,
    no_cd: bool,
    json: bool,
) -> Result<(), Error> {
    let slug = slug.as_deref().map(bay::Slug::parse).transpose()?;
    let summary = summary
        .as_deref()
        .map(manifest::validate_summary)
        .transpose()?;
    let description = match description.as_deref() {
        Some("-") => Some(read_stdin("description")?),
        Some(value) => Some(value.to_owned()),
        None => None,
    };
    let description = description
        .as_deref()
        .map(manifest::validate_description)
        .transpose()?;
    let resolved = config::load()?;
    let root = resolved.config.absolute_workbays_root()?;
    let home = env::var_os("HOME");
    // Both flags together are refused, so a run either asked for the
    // move, declined it, or left the decision to the configuration.
    let cd = !no_cd && (cd || resolved.config.cd_after_create());
    let created = match slug {
        Some(slug) => bay::create(root, &slug, summary.as_deref(), description.as_deref())?,
        None => bay::create_generated(root, summary.as_deref(), description.as_deref())?,
    };

    if json {
        println!("{}", created.to_json()?);
    } else {
        println!("{}", created.describe(home.clone()));
    }

    if cd && let Err(reason) = direct_shell(&created.path) {
        warn_not_moved(
            &format!("created {}", created.clause(home.clone())),
            &reason,
        );
    }

    // A create reads the skill store only when the configuration
    // asks for it, so a machine that keeps its stubs elsewhere is
    // not read on every bay.
    if resolved.config.check_installed_skills() {
        for warning in agent::stale_skill_warnings(home) {
            eprintln!("warning: {warning}");
        }
    }

    Ok(())
}

/// Runs `bay add`.
pub(super) fn add_project(value: String, bay: Option<String>, json: bool) -> Result<(), Error> {
    // A value written as a URL is validated before the bay is
    // resolved, so a URL bay cannot clone is reported before
    // anything else is looked at.
    let request = AddTarget::parse(&value)?;
    let (resolved, _, path) = target(bay.as_deref())?;

    let added = match request {
        AddTarget::Url(repo) => repo::add(&path, &repo)?,
        AddTarget::Name(name) => {
            let libraries = resolved.config.absolute_project_library()?;
            let project = library::find(libraries, &name, &resolved.path)?;
            repo::add_from_library(&path, &project)?
        }
    };

    if json {
        println!("{}", added.to_json()?);
    } else {
        println!("{}", added.describe(env::var_os("HOME")));
    }

    if let Some(source) = &added.source
        && !added.has_remote
    {
        eprintln!(
            "warning: {} has no remote, so the project's only remote is the checkout it came from",
            bay::abbreviate_home(source, env::var_os("HOME"))
        );
    }

    Ok(())
}

/// Runs `bay projects`.
pub(super) fn show_projects(json: bool) -> Result<(), Error> {
    let resolved = config::load()?;
    let libraries = resolved.config.absolute_project_library()?;
    let listing = library::list(libraries)?;

    if json {
        println!("{}", listing.to_json()?);
    } else {
        println!("{}", listing.describe(env::var_os("HOME")));
    }

    Ok(())
}

/// Runs `bay libraries`.
pub(super) fn run_libraries(command: LibrariesCommand) -> Result<(), Error> {
    match command {
        LibrariesCommand::Update {
            library,
            threads,
            continue_on_failure,
            json,
        } => update_libraries(library, threads, continue_on_failure, json),
    }
}

/// Runs `bay libraries update`.
fn update_libraries(
    library: Vec<PathBuf>,
    threads: Option<usize>,
    continue_on_failure: bool,
    json: bool,
) -> Result<(), Error> {
    let resolved = config::load()?;
    let configured = resolved.config.absolute_project_library()?;
    let libraries = select_libraries(configured, &library, env::var_os("HOME"))?;
    let options = library::UpdateOptions {
        threads: threads.unwrap_or_else(|| resolved.config.library_update_threads()),
        failure_threshold: resolved.config.library_update_failure_threshold(),
        continue_on_failure,
    };
    let mut stdout = std::io::stdout().lock();
    let mut output_open = true;
    let report = library::update(&libraries, options, |project| {
        if !json && output_open && writeln!(stdout, "{}", project.describe()).is_err() {
            output_open = false;
        }
    })?;

    if json {
        let text = report.to_json()?;
        let _ = writeln!(stdout, "{text}");
    } else if output_open {
        let _ = writeln!(stdout, "{}", report.describe());
    }

    if report.aborted {
        return Err(Error::ProjectUpdateAborted {
            threshold: options.failure_threshold,
            not_attempted: report.not_attempted,
        });
    }

    let failed = report.failed_count();
    if failed > 0 {
        return Err(Error::ProjectUpdateFailed {
            failed,
            total: report.projects.len(),
        });
    }

    Ok(())
}

/// Runs `bay cd`.
pub(super) fn change_directory(slug: &str) -> Result<(), Error> {
    // A name is validated before anything else, as it is by every
    // command that takes one.
    let slug = bay::Slug::parse(slug)?;

    // A shell without the integration has nowhere to move, so it is
    // reported before the configuration is read: the command cannot
    // do what it was asked whatever the bay turns out to be.
    let directive = completion::directive_file()?;
    let (_, _, path) = target(Some(slug.as_str()))?;
    completion::write_directive(&directive, &path)?;

    Ok(())
}

/// Runs `bay list`.
pub(super) fn list_bays(archived: bool, json: bool) -> Result<(), Error> {
    let resolved = config::load()?;
    let root = resolved.config.absolute_workbays_root()?;
    let location = if archived {
        bay::Location::Archive
    } else {
        bay::Location::Root
    };
    let from = env::current_dir().ok();
    let listing = bay::list(root, location, from.as_deref())?;

    if json {
        println!("{}", listing.to_json()?);
    } else {
        println!("{}", listing.describe(env::var_os("HOME")));
    }

    for warning in &listing.warnings {
        eprintln!("warning: {warning}");
    }
    for bay in &listing.bays {
        warn_manifest(&bay.path, &bay.manifest);
    }

    Ok(())
}

/// Runs `bay status`.
pub(super) fn show_status(bay: Option<String>, json: bool) -> Result<(), Error> {
    let (_, _, path) = target(bay.as_deref())?;
    let status = bay::status(&path)?;

    if json {
        println!("{}", status.to_json()?);
    } else {
        println!("{}", status.describe(env::var_os("HOME")));
    }

    for warning in status.warnings() {
        eprintln!("warning: {warning}");
    }
    warn_manifest(&path, &status.manifest);

    Ok(())
}

/// Runs `bay close`.
pub(super) fn close_bay(
    bay: Option<String>,
    force: bool,
    cd: bool,
    no_cd: bool,
    json: bool,
) -> Result<(), Error> {
    let (resolved, root, path) = target(bay.as_deref())?;

    // A bay is archived by renaming its directory, so a process
    // whose working directory is inside it keeps that directory,
    // now below the archive, and everything it writes lands there.
    let left_behind = env::current_dir()
        .ok()
        .is_some_and(|from| bay::contains(&path, &from));

    // Both flags together are refused, so a run either asked for the
    // move, declined it, or left the decision to the configuration.
    let move_shell = if no_cd {
        config::CloseMove::Declined
    } else if cd {
        config::CloseMove::Requested
    } else {
        resolved.config.cd_after_close()
    };

    let archived = bay::close(&root, &path, force)?;

    if json {
        println!("{}", archived.to_json()?);
    } else {
        println!("{}", archived.describe(env::var_os("HOME")));
    }

    if let Some(discarded) = &archived.discarded {
        eprintln!(
            "warning: forced close archived work that is not stored anywhere else: {discarded}"
        );
    }

    for warning in &archived.warnings {
        eprintln!("warning: {warning}");
    }

    if left_behind {
        leave_the_archive(&resolved, move_shell, &archived);
    }
    warn_manifest(&archived.path, &archived.manifest);

    Ok(())
}

/// Runs `bay restore`.
pub(super) fn restore_bay(name: &str, cd: bool, no_cd: bool, json: bool) -> Result<(), Error> {
    // The name is validated before the configuration is read, so a
    // value that cannot name an archive entry is reported before
    // an environment problem, as the other commands report their
    // target.
    let name = bay::ArchiveName::parse(name)?;
    let resolved = config::load()?;
    let root = resolved.config.absolute_workbays_root()?;
    let home = env::var_os("HOME");

    // A restore renames the archive entry, so a process whose
    // working directory is inside it keeps a directory that no
    // longer exists once the bay is back in the root.
    let entry = bay::archived_path(root, &name);
    let left_behind = env::current_dir()
        .ok()
        .is_some_and(|from| bay::contains(&entry, &from));

    // A shell standing in the entry follows the bay whatever the
    // configuration says, because the directory it holds is gone.
    // The setting decides only the move into a bay the shell was
    // not already inside, and `--no-cd` declines either move.
    let move_shell = !no_cd && (left_behind || cd || resolved.config.cd_after_restore());

    let restored = bay::restore(root, &name)?;

    if json {
        println!("{}", restored.to_json()?);
    } else {
        println!("{}", restored.describe(home.clone()));
    }

    follow_the_restored_bay(&restored, left_behind, move_shell);
    warn_manifest(&restored.path, &restored.manifest);

    Ok(())
}

/// Runs `bay prune`.
pub(super) fn prune_bays(days: Option<u64>, dry_run: bool, json: bool) -> Result<(), Error> {
    let resolved = config::load()?;
    let root = resolved.config.absolute_workbays_root()?;
    let days = days.unwrap_or_else(|| resolved.config.archive_retention_days());
    let cutoff = bay::prune_cutoff(Timestamp::now(), days);
    let from = env::current_dir().ok();
    let plan = bay::plan_prune(root, cutoff, days, from.as_deref())?;

    for warning in &plan.warnings {
        eprintln!("warning: {warning}");
    }

    let pruned = plan.execute(dry_run)?;

    if json {
        println!("{}", pruned.to_json()?);
    } else {
        println!("{}", pruned.describe(env::var_os("HOME")));
    }

    Ok(())
}

/// Runs `bay shell`.
pub(super) fn run_shell(command: ShellCommand) -> Result<(), Error> {
    match command {
        ShellCommand::Init { shell } => init_shell(shell),
    }
}

/// Runs `bay shell init`.
fn init_shell(shell: completion::Shell) -> Result<(), Error> {
    print!("{}", completion::init(shell));
    Ok(())
}

/// Runs `bay skills`.
pub(super) fn run_skills(command: SkillsCommand) -> Result<(), Error> {
    match command {
        SkillsCommand::List { json } => list_skills(json),
        SkillsCommand::Status { dir, json } => show_skill_status(dir, json),
        SkillsCommand::Get { name, json } => get_skill(name, json),
        SkillsCommand::Install { dir, force, json } => install_skills(dir, force, json),
        SkillsCommand::Update { dir, force, json } => update_skills(dir, force, json),
        SkillsCommand::Remove { dir, force, json } => remove_skills(dir, force, json),
    }
}

/// Runs `bay skills list`.
fn list_skills(json: bool) -> Result<(), Error> {
    if json {
        println!("{}", agent::Skill::catalog_to_json()?);
    } else {
        print!("{}", agent::Skill::catalog());
    }

    Ok(())
}

/// Runs `bay skills status`.
fn show_skill_status(dir: Option<PathBuf>, json: bool) -> Result<(), Error> {
    let home = env::var_os("HOME");
    let root = agent::skill_root(dir, home.clone())?;
    let reported = agent::status(&root);

    if json {
        println!("{}", agent::Inspection::to_json(&reported)?);
    } else {
        for (index, inspection) in reported.iter().enumerate() {
            if index > 0 {
                println!();
            }
            println!("{}", inspection.describe(&root, home.clone()));
        }
    }

    Ok(())
}

/// Runs `bay skills get`.
fn get_skill(name: String, json: bool) -> Result<(), Error> {
    let skill = agent::Skill::find(&name).ok_or(Error::UnknownSkill { name })?;
    if json {
        println!("{}", skill.to_json()?);
    } else {
        print!("{}", skill.guide);
    }

    Ok(())
}

/// Runs `bay skills install`.
fn install_skills(dir: Option<PathBuf>, force: bool, json: bool) -> Result<(), Error> {
    let home = env::var_os("HOME");
    let root = agent::skill_root(dir, home.clone())?;
    let installed = agent::install_all(&root, force)?;

    if json {
        println!("{}", agent::Installed::to_json(&installed)?);
    } else {
        for item in &installed {
            println!("{}", item.describe(home.clone()));
        }
    }

    Ok(())
}

/// Runs `bay skills update`.
fn update_skills(dir: Option<PathBuf>, force: bool, json: bool) -> Result<(), Error> {
    let home = env::var_os("HOME");
    let root = agent::skill_root(dir, home.clone())?;
    let updated = agent::update_all(&root, force)?;

    if json {
        println!("{}", agent::Updated::to_json(&updated)?);
    } else {
        for item in &updated {
            println!("{}", item.describe(&root, home.clone()));
        }
    }

    Ok(())
}

/// Runs `bay skills remove`.
fn remove_skills(dir: Option<PathBuf>, force: bool, json: bool) -> Result<(), Error> {
    let home = env::var_os("HOME");
    let root = agent::skill_root(dir, home.clone())?;
    let removed = agent::remove_all(&root, force)?;

    if json {
        println!("{}", agent::Removed::to_json(&removed)?);
    } else {
        for item in &removed {
            println!("{}", item.describe(&root, home.clone()));
        }
    }

    Ok(())
}

/// Runs `bay config`.
pub(super) fn run_config(command: ConfigCommand) -> Result<(), Error> {
    match command {
        ConfigCommand::Init { json } => init_config(json),
        ConfigCommand::Update {
            print,
            output_file,
            json,
        } => update_config(print, output_file, json),
        ConfigCommand::Show { json } => show_config(json),
    }
}

/// Runs `bay config init`.
fn init_config(json: bool) -> Result<(), Error> {
    let seeded = config::seed()?;
    if json {
        println!("{}", seeded.to_json()?);
    } else {
        println!("{}", seeded.describe());
    }

    Ok(())
}

/// Runs `bay config update`.
fn update_config(print: bool, output_file: Option<PathBuf>, json: bool) -> Result<(), Error> {
    if print {
        let rendered = config::render_update()?;
        if json {
            println!("{}", rendered.to_json()?);
        } else {
            print!("{}", rendered.config);
        }
        return Ok(());
    }

    let updated = match output_file {
        Some(path) => config::update_to(&path)?,
        None => config::update()?,
    };
    if json {
        println!("{}", updated.to_json()?);
    } else {
        println!("{}", updated.describe());
    }

    Ok(())
}

/// Runs `bay config show`.
fn show_config(json: bool) -> Result<(), Error> {
    let resolved = config::load()?;
    if json {
        println!("{}", resolved.to_json()?);
    } else {
        println!("{}", resolved.describe());
    }

    Ok(())
}

/// Narrows the configured project libraries to the ones chosen on the command
/// line, keeping the order the configuration lists them in.
///
/// A `--library` value uses the same path syntax as a configuration path and
/// must name a configured library. Naming one that is not configured is an
/// error rather than an empty run, because a mistyped path would otherwise
/// look like an update that had nothing to do.
fn select_libraries(
    configured: &[PathBuf],
    requested: &[PathBuf],
    home: Option<OsString>,
) -> Result<Vec<PathBuf>, Error> {
    if requested.is_empty() {
        return Ok(configured.to_vec());
    }

    let mut selected: Vec<PathBuf> = Vec::new();
    for value in requested {
        let path = config::setting_path(value.clone(), "--library", home.clone())?;
        if !path.is_absolute() {
            return Err(Error::NoHomeForSetting {
                setting: "--library",
            });
        }
        if !configured.contains(&path) {
            return Err(Error::ProjectLibraryNotConfigured { path });
        }
        if !selected.contains(&path) {
            selected.push(path);
        }
    }

    Ok(configured
        .iter()
        .filter(|library| selected.contains(library))
        .cloned()
        .collect())
}
