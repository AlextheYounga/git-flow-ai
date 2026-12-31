use crate::recall::cli;
use clap::{ArgMatches, Command};

use crate::errors::FlowError;

pub fn command() -> Command {
    cli::command()
}

pub fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    cli::run(matches).map_err(|error| FlowError::External(format!("{error:#}")))
}
