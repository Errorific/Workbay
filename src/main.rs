use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use clap_complete::env::CompleteEnv;
use workbay::{Cli, completion};

fn main() -> ExitCode {
    // Must run before anything writes to stdout, and returns immediately unless
    // a shell is asking for completions.
    CompleteEnv::with_factory(Cli::command)
        .var(completion::COMPLETE_VAR)
        .complete();

    match Cli::parse().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bay: {error}");
            ExitCode::FAILURE
        }
    }
}
