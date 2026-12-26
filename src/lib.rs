//! Workbay gives each agent task its own workspace, a bay, holding as many
//! project checkouts as the task needs.

pub mod agent;
pub mod bay;
pub mod check;
pub mod completion;
pub mod config;
pub mod error;
pub mod library;
pub mod manifest;
pub mod repo;

mod git;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter};
use jiff::Timestamp;

pub use error::Error;

/// The `bay` command line.
#[derive(Debug, Parser)]
#[command(name = "bay", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a bay, its manifest, and its agent instructions
    Create {
        /// Name of the new bay, which becomes its directory name
        ///
        /// When omitted, bay generates a name from three random words.
        slug: Option<String>,
        /// Short single-line summary shown in bay listings
        ///
        /// Surrounding whitespace is trimmed. The value must be single-line,
        /// free of control characters, and at most 180 characters.
        #[arg(long, value_name = "TEXT")]
        summary: Option<String>,
        /// Longer free-form description of the bay
        ///
        /// Read from stdin when given `-`.
        #[arg(long, value_name = "TEXT")]
        description: Option<String>,
        /// Move the shell into the new bay after creating it
        ///
        /// This needs the shell integration, which is the line `bay shell init
        /// zsh` prints. Without it the bay is still created and the command
        /// warns that the shell did not move.
        #[arg(long, conflicts_with = "no_cd")]
        cd: bool,
        /// Leave the shell where it is, even when the configuration moves it
        #[arg(long)]
        no_cd: bool,
        /// Render the created bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Read or update a bay's short single-line summary
    Summary(TextFieldCommand),
    /// Read or update a bay's longer description
    Description(TextFieldCommand),
    /// Add a project to a bay, from a URL or from a project library
    Add {
        /// Repository URL, or the name of a project in a project library
        #[arg(add = ArgValueCompleter::new(completion::project_target))]
        target: String,
        /// Bay to add it to, defaulting to the bay holding the working directory
        #[arg(long, value_name = "SLUG", add = ArgValueCandidates::new(completion::bay_names))]
        bay: Option<String>,
        /// Render the added project as JSON
        #[arg(long)]
        json: bool,
    },
    /// List the projects available from the configured project libraries
    Projects {
        /// Render the projects as JSON
        #[arg(long)]
        json: bool,
    },
    /// Update the projects in the configured project libraries
    Libraries {
        #[command(subcommand)]
        command: LibrariesCommand,
    },
    /// Move the shell into a bay
    ///
    /// This needs the shell integration, which is the line `bay shell init zsh`
    /// prints: a command cannot change the working directory of the shell that
    /// ran it, so the integration changes directory after the command finishes.
    Cd {
        /// Bay to move the shell into
        #[arg(add = ArgValueCandidates::new(completion::bay_names))]
        slug: String,
    },
    /// List the bays in the workbays root, or the archived bays
    List {
        /// List archived bays instead of live ones
        #[arg(long)]
        archived: bool,
        /// Render the bays as JSON
        #[arg(long)]
        json: bool,
    },
    /// Report a bay and what its projects hold that exists nowhere else
    Status {
        /// Bay to report, defaulting to the bay holding the working directory
        #[arg(long, value_name = "SLUG", add = ArgValueCandidates::new(completion::bay_names))]
        bay: Option<String>,
        /// Render the bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Archive a bay, refusing if status finds work that is not safely stored
    Close {
        /// Bay to close, defaulting to the bay holding the working directory
        #[arg(long, value_name = "SLUG", add = ArgValueCandidates::new(completion::bay_names))]
        bay: Option<String>,
        /// Archive the bay even if status finds work that is not safely stored
        #[arg(long)]
        force: bool,
        /// Move the shell out of the bay when archiving it leaves the shell
        /// inside the archive
        ///
        /// This needs the shell integration, which is the line `bay shell init
        /// zsh` prints. Without it the bay is still archived and the command
        /// warns that the shell did not move.
        #[arg(long, conflicts_with = "no_cd")]
        cd: bool,
        /// Leave the shell where it is, even when the configuration moves it
        #[arg(long)]
        no_cd: bool,
        /// Render the archived bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Restore an archived bay to the workbays root
    Restore {
        /// Name of the archived bay's directory, including its archive date
        #[arg(add = ArgValueCandidates::new(completion::archived_names))]
        name: String,
        /// Move the shell into the restored bay after restoring it
        ///
        /// This needs the shell integration, which is the line `bay shell init
        /// zsh` prints. Without it the bay is still restored and the command
        /// warns that the shell did not move.
        #[arg(long, conflicts_with = "no_cd")]
        cd: bool,
        /// Leave the shell where it is, even when the configuration asks or
        /// the shell stands in the archived bay
        #[arg(long)]
        no_cd: bool,
        /// Render the restored bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Prune archived bays older than the retention period
    Prune {
        /// Prune archived bays archived more than this many days ago
        ///
        /// Overrides archive_retention_days for this run.
        #[arg(long, value_name = "DAYS", value_parser = positive_days)]
        days: Option<u64>,
        /// Report what would be pruned without removing anything
        #[arg(long)]
        dry_run: bool,
        /// Render the pruned bays as JSON
        #[arg(long)]
        json: bool,
    },
    /// List, print, report, install, update, or remove the agent skills bundled
    /// with bay
    Skills {
        #[command(subcommand)]
        command: SkillsCommand,
    },
    /// Print the shell integration that completes bay names and lets a command
    /// change directory
    Shell {
        #[command(subcommand)]
        command: ShellCommand,
    },
    /// Read or write the user configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

/// Arguments shared by the summary and description commands.
#[derive(Debug, Args)]
pub struct TextFieldCommand {
    #[command(subcommand)]
    pub action: Option<TextFieldAction>,
    /// Bay to target, defaulting to the bay holding the working directory
    #[arg(long, value_name = "SLUG", global = true, add = ArgValueCandidates::new(completion::bay_names))]
    pub bay: Option<String>,
    /// Render the bay as JSON
    #[arg(long, global = true)]
    pub json: bool,
}

/// The operations a summary or description command can perform.
#[derive(Debug, Subcommand)]
pub enum TextFieldAction {
    /// Set the value, reading stdin when no text argument is given
    Set {
        /// Text to store; stdin is read when omitted
        text: Option<String>,
    },
    /// Remove the stored value
    Clear,
}

#[derive(Debug, Subcommand)]
pub enum LibrariesCommand {
    /// Fetch and fast-forward the projects in the configured project libraries
    Update {
        /// Update only this configured project library, repeating for more
        #[arg(long, value_name = "PATH")]
        library: Vec<PathBuf>,
        /// Render the update report as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Write a starter configuration file
    Init {
        /// Render the created path as JSON
        #[arg(long)]
        json: bool,
    },
    /// Report the configuration bay resolves and the file it came from
    Show {
        /// Render the configuration as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ShellCommand {
    /// Print the integration to evaluate from a shell's startup file
    ///
    /// Add the line it names to the startup file, then start a new shell. For
    /// zsh that is:
    ///
    ///   if command -v bay >/dev/null 2>&1; then eval "$(command bay shell init zsh)"; fi
    Init {
        /// Shell to print the integration for
        #[arg(value_enum)]
        shell: completion::Shell,
    },
}

#[derive(Debug, Subcommand)]
pub enum SkillsCommand {
    /// List every bundled skill and what it covers
    List {
        /// Render the skills as JSON
        #[arg(long)]
        json: bool,
    },
    /// Report each installable skill's installed state in a skill store
    Status {
        /// Root directory of the skill store, defaulting to ~/.agents
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
        /// Render the states as JSON
        #[arg(long)]
        json: bool,
    },
    /// Print a bundled skill's guide
    Get {
        /// Name of the skill to print
        name: String,
        /// Render the guide as JSON, including its content
        #[arg(long)]
        json: bool,
    },
    /// Install the bundled skill stubs into a skill store
    Install {
        /// Root directory of the skill store, defaulting to ~/.agents
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
        /// Replace whatever is installed at a skill's path, including a newer
        /// stub or a file bay cannot account for
        #[arg(long)]
        force: bool,
        /// Render the installations as JSON
        #[arg(long)]
        json: bool,
    },
    /// Update the bundled skill stubs already installed in a skill store
    Update {
        /// Root directory of the skill store, defaulting to ~/.agents
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
        /// Replace an installed stub that is newer than the bundled one, or
        /// that bay cannot account for
        #[arg(long)]
        force: bool,
        /// Render the updates as JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove the bundled skill stubs installed in a skill store
    Remove {
        /// Root directory of the skill store, defaulting to ~/.agents
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
        /// Remove an installed stub that is newer than the bundled one, or
        /// that bay cannot account for
        #[arg(long)]
        force: bool,
        /// Render the removals as JSON
        #[arg(long)]
        json: bool,
    },
}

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

impl Cli {
    /// Runs the requested command.
    pub fn run(self) -> Result<(), Error> {
        match self.command {
            Command::Create {
                slug,
                summary,
                description,
                cd,
                no_cd,
                json,
            } => {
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
                    Some(slug) => {
                        bay::create(root, &slug, summary.as_deref(), description.as_deref())?
                    }
                    None => {
                        bay::create_generated(root, summary.as_deref(), description.as_deref())?
                    }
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
            }
            Command::Summary(command) => handle_text_field(command, TextField::Summary)?,
            Command::Description(command) => handle_text_field(command, TextField::Description)?,
            Command::Add {
                target: value,
                bay,
                json,
            } => {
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
            }
            Command::Projects { json } => {
                let resolved = config::load()?;
                let libraries = resolved.config.absolute_project_library()?;
                let listing = library::list(libraries)?;

                if json {
                    println!("{}", listing.to_json()?);
                } else {
                    println!("{}", listing.describe(env::var_os("HOME")));
                }
            }
            Command::Libraries { command } => match command {
                LibrariesCommand::Update { library, json } => {
                    let resolved = config::load()?;
                    let configured = resolved.config.absolute_project_library()?;
                    let libraries = select_libraries(configured, &library, env::var_os("HOME"))?;
                    let mut stdout = std::io::stdout().lock();
                    let mut output_open = true;
                    let report = library::update(&libraries, |project| {
                        if !json
                            && output_open
                            && writeln!(stdout, "{}", project.describe()).is_err()
                        {
                            output_open = false;
                        }
                    })?;

                    if json {
                        let text = report.to_json()?;
                        let _ = writeln!(stdout, "{text}");
                    } else if output_open {
                        let _ = writeln!(stdout, "{}", report.describe());
                    }

                    let failed = report.failed_count();
                    if failed > 0 {
                        return Err(Error::ProjectUpdateFailed {
                            failed,
                            total: report.projects.len(),
                        });
                    }
                }
            },
            Command::Cd { slug } => {
                // A name is validated before anything else, as it is by every
                // command that takes one.
                let slug = bay::Slug::parse(&slug)?;

                // A shell without the integration has nowhere to move, so it is
                // reported before the configuration is read: the command cannot
                // do what it was asked whatever the bay turns out to be.
                let directive = completion::directive_file()?;
                let (_, _, path) = target(Some(slug.as_str()))?;
                completion::write_directive(&directive, &path)?;
            }
            Command::List { archived, json } => {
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
            }
            Command::Status { bay, json } => {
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
            }
            Command::Close {
                bay,
                force,
                cd,
                no_cd,
                json,
            } => {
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
            }
            Command::Restore {
                name,
                cd,
                no_cd,
                json,
            } => {
                // The name is validated before the configuration is read, so a
                // value that cannot name an archive entry is reported before
                // an environment problem, as the other commands report their
                // target.
                let name = bay::ArchiveName::parse(&name)?;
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
                let move_shell =
                    !no_cd && (left_behind || cd || resolved.config.cd_after_restore());

                let restored = bay::restore(root, &name)?;

                if json {
                    println!("{}", restored.to_json()?);
                } else {
                    println!("{}", restored.describe(home.clone()));
                }

                follow_the_restored_bay(&restored, left_behind, move_shell);
                warn_manifest(&restored.path, &restored.manifest);
            }
            Command::Prune {
                days,
                dry_run,
                json,
            } => {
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
            }
            Command::Shell { command } => match command {
                ShellCommand::Init { shell } => print!("{}", completion::init(shell)),
            },
            Command::Skills { command } => match command {
                SkillsCommand::List { json } => {
                    if json {
                        println!("{}", agent::Skill::catalog_to_json()?);
                    } else {
                        print!("{}", agent::Skill::catalog());
                    }
                }
                SkillsCommand::Status { dir, json } => {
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
                }
                SkillsCommand::Get { name, json } => {
                    let skill = agent::Skill::find(&name).ok_or(Error::UnknownSkill { name })?;
                    if json {
                        println!("{}", skill.to_json()?);
                    } else {
                        print!("{}", skill.guide);
                    }
                }
                SkillsCommand::Install { dir, force, json } => {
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
                }
                SkillsCommand::Update { dir, force, json } => {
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
                }
                SkillsCommand::Remove { dir, force, json } => {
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
                }
            },
            Command::Config { command } => match command {
                ConfigCommand::Init { json } => {
                    let seeded = config::seed()?;
                    if json {
                        println!("{}", seeded.to_json()?);
                    } else {
                        println!("{}", seeded.describe());
                    }
                }
                ConfigCommand::Show { json } => {
                    let resolved = config::load()?;
                    if json {
                        println!("{}", resolved.to_json()?);
                    } else {
                        println!("{}", resolved.describe());
                    }
                }
            },
        }

        Ok(())
    }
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

/// Takes the shell out of a bay that `bay close` archived from under it.
///
/// The shell belongs in the directory `cd_after_close_target` names, which
/// defaults to the home directory. Everything else here exists because the
/// directory the shell holds no longer exists: a run that asked for the move
/// reports why the shell did not make it, and a run that left the decision to
/// the default falls back to the warning that names where to go instead.
fn leave_the_archive(
    resolved: &config::Resolved,
    move_shell: config::CloseMove,
    archived: &bay::Archived,
) {
    let home = env::var_os("HOME");
    // The directory is checked before it is named anywhere, so neither the
    // directive nor the advice can point at a path the shell could not enter. A
    // configured directory that cannot be used falls back to the home directory
    // in the advice, which is where the shell goes when nothing is configured.
    let target = usable_target(&resolved.config);
    let reason = match (move_shell, &target) {
        (config::CloseMove::Declined, _) => None,
        (_, Ok(target)) => match direct_shell(target) {
            Ok(()) => return,
            Err(reason) => Some(reason),
        },
        (_, Err(reason)) => Some(reason.clone()),
    };

    eprintln!(
        "warning: the working directory was inside the bay, so it now points into the archive; run cd {} to leave it",
        match &target {
            Ok(target) => bay::abbreviate_home(target, home.clone()),
            Err(_) => "~".to_owned(),
        }
    );

    if let (config::CloseMove::Requested, Some(reason)) = (move_shell, reason) {
        warn_not_moved(&format!("archived {}", archived.clause(home)), &reason);
    }
}

/// The directory `bay close` moves the shell into, once it is known to be one.
///
/// A target that cannot be resolved, or that is not a directory, is left alone
/// rather than written into a directive, because a shell that tried to enter it
/// would report the failure above the command's own output.
fn usable_target(config: &config::Config) -> Result<&Path, String> {
    let target = config
        .absolute_cd_after_close_target()
        .map_err(|error| error.to_string())?;

    match fs::metadata(target) {
        Ok(metadata) if metadata.is_dir() => Ok(target),
        Ok(_) => Err(format!("{} is not a directory", target.display())),
        Err(error) => Err(format!("{} cannot be entered: {error}", target.display())),
    }
}

/// Asks the shell that ran `bay` to change into `directory`.
///
/// Reports the reason a shell cannot be moved, so a command decides whether
/// that reason is worth saying.
fn direct_shell(directory: &Path) -> Result<(), String> {
    let reason = match completion::directive_file() {
        Ok(directive) => match completion::write_directive(&directive, directory) {
            Ok(()) => return Ok(()),
            Err(error) => error.to_string(),
        },
        // The error prefixes the shared reason with "no shell to move", which
        // would read as the command having failed, so its own framing is dropped
        // and the reason it shares with `bay cd` is used on its own.
        Err(Error::NoShellToMove) => completion::NO_SHELL_REASON.to_owned(),
        Err(error) => error.to_string(),
    };

    Err(reason)
}

/// Moves the shell onto a bay that `bay restore` put back in the root.
///
/// A shell that was standing in the archive entry follows the bay, because the
/// directory it holds no longer exists and the bay's live directory is exactly
/// where it belongs. `--no-cd` declines that, and a shell somewhere else moves
/// only when the configuration or `--cd` asks it to. Either way a shell that is
/// left in the archive is told where the bay went and why it did not follow.
fn follow_the_restored_bay(restored: &bay::Restored, left_behind: bool, move_shell: bool) {
    let home = env::var_os("HOME");
    let reason = if move_shell {
        match direct_shell(&restored.path) {
            Ok(()) => return,
            Err(reason) => Some(reason),
        }
    } else {
        None
    };

    if left_behind {
        eprintln!(
            "warning: the working directory was inside the archived bay, so it no longer exists; run cd {} to follow it",
            bay::abbreviate_home(&restored.path, home.clone())
        );
    }

    if let Some(reason) = reason {
        warn_not_moved(&format!("restored {}", restored.clause(home)), &reason);
    }
}

/// Reports a command that succeeded but could not move the shell.
///
/// The warning names the bay as well as the problem, because someone reading
/// only stderr cannot otherwise tell whether the bay was put in place.
fn warn_not_moved(action: &str, reason: &str) {
    eprintln!("warning: {action}, but the shell did not change directory: {reason}");
}

/// Warns about a manifest this binary does not fully agree with.
///
/// Warnings name the manifest path and go to stderr so JSON output stays
/// parseable. They cover a version this binary does not write and stored
/// summary or description values that violate the manifest contract.
fn warn_manifest(bay: &Path, manifest: &manifest::Manifest) {
    if let Some(warning) = manifest::version_warning(bay, manifest) {
        eprintln!("warning: {warning}");
    }
    for warning in manifest::content_warnings(bay, manifest) {
        eprintln!("warning: {warning}");
    }
}

/// Which text field the summary or description commands operate on.
#[derive(Clone, Copy, Debug)]
enum TextField {
    Summary,
    Description,
}

impl TextField {
    fn name(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Description => "description",
        }
    }

    fn validate(self, value: &str) -> Result<String, Error> {
        match self {
            Self::Summary => manifest::validate_summary(value),
            Self::Description => manifest::validate_description(value),
        }
    }
}

/// Runs `bay summary` or `bay description`.
fn handle_text_field(command: TextFieldCommand, field: TextField) -> Result<(), Error> {
    match command.action {
        None => {
            let (_, _, path) = target(command.bay.as_deref())?;
            let details = bay::details(&path)?;
            warn_manifest(&details.path, &details.manifest);
            let value = match field {
                TextField::Summary => details.summary(),
                TextField::Description => details.description(),
            }
            .ok_or_else(|| Error::FieldNotSet {
                field: field.name(),
                name: details.name.to_string_lossy().into_owned(),
            })?;

            if command.json {
                println!("{}", details.to_json()?);
            } else {
                println!("{value}");
            }
        }
        Some(TextFieldAction::Set { text }) => {
            let raw = match text {
                Some(value) => value,
                None => read_piped_stdin(field.name())?,
            };
            let value = field.validate(&raw)?;
            let (_, _, path) = target(command.bay.as_deref())?;
            let details = match field {
                TextField::Summary => bay::set_summary(&path, &value)?,
                TextField::Description => bay::set_description(&path, &value)?,
            };
            if command.json {
                println!("{}", details.to_json()?);
            } else {
                println!(
                    "✓ Set {} for bay {}",
                    field.name(),
                    details.name.to_string_lossy()
                );
            }
            warn_manifest(&details.path, &details.manifest);
        }
        Some(TextFieldAction::Clear) => {
            let (_, _, path) = target(command.bay.as_deref())?;
            let details = match field {
                TextField::Summary => bay::clear_summary(&path)?,
                TextField::Description => bay::clear_description(&path)?,
            };
            if command.json {
                println!("{}", details.to_json()?);
            } else {
                println!(
                    "✓ Cleared {} for bay {}",
                    field.name(),
                    details.name.to_string_lossy()
                );
            }
            warn_manifest(&details.path, &details.manifest);
        }
    }

    Ok(())
}

/// Reads stdin when a set command was given no text argument.
fn read_piped_stdin(field: &'static str) -> Result<String, Error> {
    if io::stdin().is_terminal() {
        return Err(Error::MissingText { field });
    }
    read_stdin(field)
}

fn read_stdin(field: &'static str) -> Result<String, Error> {
    let mut value = String::new();
    io::stdin()
        .read_to_string(&mut value)
        .map_err(|source| Error::ReadStandardInput { field, source })?;
    Ok(value)
}

/// Parses a positive whole number of days for `bay prune --days`.
fn positive_days(value: &str) -> Result<u64, String> {
    let days: u64 = value
        .parse()
        .map_err(|_| "not a whole number of days".to_owned())?;

    if days == 0 {
        Err("number of days must be greater than zero".to_owned())
    } else {
        Ok(days)
    }
}

/// Resolves the bay a command targets, along with the root it lives under and
/// the configuration it was resolved with.
///
/// A slug is validated before the configuration is read, so a name that cannot
/// be used is reported before an environment problem.
fn target(slug: Option<&str>) -> Result<(config::Resolved, PathBuf, PathBuf), Error> {
    let slug = slug.map(bay::Slug::parse).transpose()?;
    let resolved = config::load()?;
    let root = resolved.config.absolute_workbays_root()?.to_path_buf();
    let path = match slug {
        Some(slug) => bay::find_named(&root, &slug)?,
        None => {
            let from = env::current_dir().map_err(|source| Error::WorkingDirectory { source })?;
            bay::find_containing(&root, &from)?
        }
    };

    Ok((resolved, root, path))
}
