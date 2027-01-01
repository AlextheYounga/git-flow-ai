use std::path::Path;

use clap::{Arg, ArgMatches, Command};

use crate::{commit_capture, errors::FlowError};

pub(in crate::cmd) fn command() -> Command {
    Command::new("provenance")
        .hide(true)
        .subcommand(Command::new("pre-commit"))
        .subcommand(Command::new("commit-msg").arg(Arg::new("file").required(true).value_name("FILE")))
        .subcommand(Command::new("post-commit"))
}

pub(in crate::cmd) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("pre-commit", _)) => commit_capture::pre_commit().map_err(FlowError::External),
        Some(("commit-msg", arguments)) => {
            let file = arguments.get_one::<String>("file").map_or("", String::as_str);
            commit_capture::commit_msg(Path::new(file)).map_err(FlowError::External)
        }
        Some(("post-commit", _)) => commit_capture::post_commit().map_err(FlowError::External),
        _ => Ok(()),
    }
}
