use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter};

use crate::completion;
use crate::error::Error;

use super::commands::{
    add_project, change_directory, close_bay, create_bay, list_bays, prune_bays, restore_bay,
    run_config, run_libraries, run_shell, run_skills, show_projects, show_status,
};
use super::{TextField, handle_text_field, positive_days, positive_threads};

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
        /// Update up to this many projects at once
        ///
        /// Overrides library_update_threads for this run.
        #[arg(long, value_name = "N", value_parser = positive_threads)]
        threads: Option<usize>,
        /// Keep updating projects after reaching the failure threshold
        #[arg(long)]
        continue_on_failure: bool,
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
    /// Rewrite the configuration from the current template, keeping its settings
    Update {
        /// Print the updated configuration instead of writing it
        #[arg(long)]
        print: bool,
        /// Write the updated configuration to this path instead of the config
        #[arg(long, value_name = "PATH", conflicts_with = "print")]
        output_file: Option<PathBuf>,
        /// Render the result as JSON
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
            } => create_bay(slug, summary, description, cd, no_cd, json),
            Command::Summary(command) => handle_text_field(command, TextField::Summary),
            Command::Description(command) => handle_text_field(command, TextField::Description),
            Command::Add { target, bay, json } => add_project(target, bay, json),
            Command::Projects { json } => show_projects(json),
            Command::Libraries { command } => run_libraries(command),
            Command::Cd { slug } => change_directory(&slug),
            Command::List { archived, json } => list_bays(archived, json),
            Command::Status { bay, json } => show_status(bay, json),
            Command::Close {
                bay,
                force,
                cd,
                no_cd,
                json,
            } => close_bay(bay, force, cd, no_cd, json),
            Command::Restore {
                name,
                cd,
                no_cd,
                json,
            } => restore_bay(&name, cd, no_cd, json),
            Command::Prune {
                days,
                dry_run,
                json,
            } => prune_bays(days, dry_run, json),
            Command::Shell { command } => run_shell(command),
            Command::Skills { command } => run_skills(command),
            Command::Config { command } => run_config(command),
        }
    }
}
