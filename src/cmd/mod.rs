mod config;
mod init;
mod version;

use std::process::ExitCode;

use crate::errors::FlowError;
use clap::{Arg, ArgAction, Command};

pub fn execute() -> ExitCode {
    let mut root = root_command();
    let matches = root.clone().get_matches();

    let result = match matches.subcommand() {
        Some(("init", arguments)) => init::run(arguments),
        Some(("config", arguments)) => config::run(arguments),
        Some(("version", _)) => {
            version::run();
            Ok(())
        }
        None => {
            let _ = root.print_help();
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered command: {name}"
        ))),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

fn root_command() -> Command {
    Command::new("git-flow")
        .about("git-flow-next is a modern reimplementation of git-flow")
        .long_about(
            "git-flow-next is a modern reimplementation of git-flow in Rust that offers \
             greater flexibility while maintaining backward compatibility with git-flow-avh.\n\n\
             It provides commands for working with Git branches according to the git-flow model.",
        )
        .arg(
            Arg::new("verbose")
                .short('v')
                .long("verbose")
                .action(ArgAction::SetTrue)
                .global(true)
                .help("Enable verbose output"),
        )
        .subcommand(init::command())
        .subcommand(config::command())
        .subcommand(version::command())
}
