//! Workbay gives each agent task its own workspace, a bay, holding as many
//! project checkouts as the task needs.

pub mod bay;
pub mod config;
pub mod error;
pub mod manifest;

use std::env;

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
    /// Report which bay a command targets and what its manifest records
    Status {
        /// Bay to report, defaulting to the bay holding the working directory
        slug: Option<String>,
        /// Render the bay as JSON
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
            Command::Status { slug, json } => {
                let slug = slug.map(|slug| bay::Slug::parse(&slug)).transpose()?;
                let resolved = config::load()?;
                let root = resolved.config.absolute_workbays_root()?;
                let path = match slug {
                    Some(slug) => bay::find_named(root, &slug)?,
                    None => {
                        let from = env::current_dir()
                            .map_err(|source| Error::WorkingDirectory { source })?;
                        bay::find_containing(root, &from)?
                    }
                };
                let status = bay::status(&path)?;

                if json {
                    println!("{}", status.to_json()?);
                } else {
                    println!("{}", status.describe(env::var_os("HOME")));
                }

                if status.manifest.version != manifest::VERSION {
                    eprintln!(
                        "warning: {} was written as manifest version {}; this version of bay understands version {}",
                        path.join(manifest::FILE_NAME).display(),
                        status.manifest.version,
                        manifest::VERSION
                    );
                }
                eprintln!(
                    "warning: bay status does not yet check the bay's projects, so uncommitted, stashed, and unpushed work is not reported"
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
