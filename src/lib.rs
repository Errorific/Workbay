//! Workbay gives each agent task its own workspace, a bay, holding as many
//! project checkouts as the task needs.

pub mod bay;
pub mod config;
pub mod error;
pub mod manifest;
pub mod repo;

use std::env;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};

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
    /// Create a bay and its manifest
    Create {
        /// Name of the new bay, which becomes its directory name
        slug: String,
        /// Render the created bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Clone a repository into a bay
    Add {
        /// Repository to clone, as an https or ssh URL, or user@host:path
        url: String,
        /// Bay to add it to, defaulting to the bay holding the working directory
        slug: Option<String>,
        /// Render the added project as JSON
        #[arg(long)]
        json: bool,
    },
    /// Report which bay a command targets and what its manifest records
    Status {
        /// Bay to report, defaulting to the bay holding the working directory
        slug: Option<String>,
        /// Render the bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Archive a bay, refusing if status finds work that is not safely stored
    Close {
        /// Bay to close, defaulting to the bay holding the working directory
        slug: Option<String>,
        /// Archive the bay even if status finds work that is not safely stored
        #[arg(long)]
        force: bool,
        /// Render the archived bay as JSON
        #[arg(long)]
        json: bool,
    },
    /// Read or write the user configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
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

impl Cli {
    /// Runs the requested command.
    pub fn run(self) -> Result<(), Error> {
        match self.command {
            Command::Create { slug, json } => {
                let slug = bay::Slug::parse(&slug)?;
                let resolved = config::load()?;
                let root = resolved.config.absolute_workbays_root()?;
                let created = bay::create(root, &slug)?;
                if json {
                    println!("{}", created.to_json()?);
                } else {
                    println!("{}", created.describe(env::var_os("HOME")));
                }
            }
            Command::Add { url, slug, json } => {
                let repo = repo::Repo::parse(&url)?;
                let (_, path) = target(slug.as_deref())?;
                let added = repo::add(&path, &repo)?;
                if json {
                    println!("{}", added.to_json()?);
                } else {
                    println!("{}", added.describe(env::var_os("HOME")));
                }
            }
            Command::Status { slug, json } => {
                let (_, path) = target(slug.as_deref())?;
                let status = bay::status(&path)?;

                if json {
                    println!("{}", status.to_json()?);
                } else {
                    println!("{}", status.describe(env::var_os("HOME")));
                }

                warn_manifest_version(&path, &status.manifest);
                eprintln!(
                    "warning: bay status does not yet check the bay's projects, so uncommitted, stashed, and unpushed work is not reported"
                );
            }
            Command::Close { slug, force, json } => {
                let (root, path) = target(slug.as_deref())?;

                // A bay is archived by renaming its directory, so a process
                // whose working directory is inside it keeps that directory,
                // now below the archive, and everything it writes lands there.
                let left_behind = env::current_dir()
                    .ok()
                    .is_some_and(|from| bay::contains(&path, &from));

                let archived = bay::close(&root, &path, force)?;

                if json {
                    println!("{}", archived.to_json()?);
                } else {
                    println!("{}", archived.describe(env::var_os("HOME")));
                }

                if left_behind {
                    eprintln!(
                        "warning: the working directory was inside the bay, so it now points into the archive; run cd ~ to leave it"
                    );
                }
                warn_manifest_version(&archived.path, &archived.manifest);
                eprintln!(
                    "warning: bay close does not yet check the bay's projects; the bay was archived without checking for uncommitted, stashed, or unpushed work"
                );
            }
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

/// Warns when a manifest records a version this binary does not write.
///
/// The warning names the bay the manifest was read from, which for `bay close`
/// is the archive, because that is where the manifest is once close returns.
fn warn_manifest_version(bay: &Path, manifest: &manifest::Manifest) {
    if manifest.version != manifest::VERSION {
        eprintln!(
            "warning: {} was written as manifest version {}; this version of bay understands version {}",
            bay.join(manifest::FILE_NAME).display(),
            manifest.version,
            manifest::VERSION
        );
    }
}

/// Resolves the bay a command targets, along with the root it lives under.
///
/// A slug is validated before the configuration is read, so a name that cannot
/// be used is reported before an environment problem.
fn target(slug: Option<&str>) -> Result<(PathBuf, PathBuf), Error> {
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

    Ok((root, path))
}
