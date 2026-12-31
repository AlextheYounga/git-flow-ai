mod add;
mod common;
mod delete;
mod edit;
mod list;
mod rename;
mod status;
mod sync;

use clap::{ArgMatches, Command};

use crate::errors::FlowError;

pub fn command() -> Command {
    Command::new("config")
        .about("Manage git-flow configuration")
        .long_about(
            "Manage git-flow configuration for base branches and topic branch types.\n\n\
             Base branches are long-living branches like main, develop, staging, production.\n\
             Topic branches are short-living branches like feature, release, hotfix.",
        )
        .subcommand(add::command())
        .subcommand(delete::command())
        .subcommand(edit::command())
        .subcommand(list::command())
        .subcommand(rename::command())
        .subcommand(status::command())
        .subcommand(sync::command())
}

pub fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("add", arguments)) => add::run(arguments),
        Some(("delete", arguments)) => delete::run(arguments),
        Some(("edit", arguments)) => edit::run(arguments),
        Some(("list", _)) => list::run(),
        Some(("rename", arguments)) => rename::run(arguments),
        Some(("status", _)) => status::run(),
        Some(("sync", _)) => sync::run(),
        None => {
            let mut command = command();
            command
                .print_help()
                .map_err(|error| FlowError::git("print config help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered config command: {name}"
        ))),
    }
}
