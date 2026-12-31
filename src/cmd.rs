use clap::{Arg, ArgAction, Command};

use crate::version;

pub fn execute() {
    let mut root = root_command();
    let matches = root.clone().get_matches();

    match matches.subcommand() {
        Some(("version", _)) => version::print(),
        None => {
            let _ = root.print_help();
            println!();
        }
        Some((name, _)) => unreachable!("unregistered command: {name}"),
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
                .help("Enable verbose output"),
        )
        .subcommand(
            Command::new("version")
                .about("Show version information")
                .long_about("Display version information for git-flow-next."),
        )
}
