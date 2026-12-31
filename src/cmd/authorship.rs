use std::path::Path;

use clap::{Arg, ArgMatches, Command};

use crate::{authorship, errors::FlowError};

pub(in crate::cmd) fn command() -> Command {
    Command::new("authorship")
        .hide(true)
        .subcommand(Command::new("hook").arg(Arg::new("file").required(true).value_name("FILE")))
}

pub(in crate::cmd) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("hook", arguments)) => {
            let file = arguments.get_one::<String>("file").map_or_default(String::as_str);
            authorship::apply_commit_msg_hook(Path::new(file)).map_err(FlowError::External)
        }
        _ => Ok(()),
    }
}
