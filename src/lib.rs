//! Workbay gives each agent task its own workspace, a bay, holding as many
//! project checkouts as the task needs.

use clap::Parser;

/// The `bay` command line.
#[derive(Debug, Parser)]
#[command(name = "bay", version, about)]
pub struct Cli {}
