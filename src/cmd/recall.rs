use clap::{ArgMatches, Command};

use crate::errors::FlowError;

pub fn command() -> Command {
    crate::recall::cli::command()
}

pub fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    crate::recall::cli::run(matches).map_err(|error| FlowError::External(format!("{error:#}")))
}
