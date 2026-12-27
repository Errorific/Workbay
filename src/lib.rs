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

mod cli;
mod commands;
mod git;

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};

pub use cli::{
    Cli, Command, ConfigCommand, LibrariesCommand, ShellCommand, SkillsCommand, TextFieldAction,
    TextFieldCommand,
};
pub use error::Error;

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

/// Parses a positive whole number of threads for `bay libraries update
/// --threads`.
fn positive_threads(value: &str) -> Result<usize, String> {
    let threads: usize = value
        .parse()
        .map_err(|_| "not a whole number of threads".to_owned())?;

    if threads == 0 {
        Err("number of threads must be greater than zero".to_owned())
    } else {
        Ok(threads)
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
