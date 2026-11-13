use std::process::ExitCode;

use clap::Parser;
use workbay::Cli;

fn main() -> ExitCode {
    match Cli::parse().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bay: {error}");
            ExitCode::FAILURE
        }
    }
}
