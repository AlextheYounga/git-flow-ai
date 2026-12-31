use crate::version;
use clap::Command;

pub fn command() -> Command {
    Command::new("version")
        .about("Show version information")
        .long_about("Display version information for git-flow-next.")
}

pub fn run() {
    version::print();
}
