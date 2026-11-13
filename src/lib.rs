//! Workbay gives each agent task its own workspace, a bay, holding as many
//! project checkouts as the task needs.

pub mod config;
pub mod error;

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
