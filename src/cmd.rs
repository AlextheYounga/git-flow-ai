mod agents;
mod authorship;
mod config;
mod delete;
mod finish;
mod hook;
mod init;
mod integrate;
mod messages;
mod notes;
mod overview;
mod provenance;
mod publish;
mod recall;
mod rename;
mod skills;
mod status;
mod topic;
mod update;
pub mod version;
mod worktree;
use std::{env, ffi::OsStr, process::ExitCode};

use clap::Command;

pub fn execute() -> ExitCode {
    let mut raw_arguments = env::args_os();
    let _program = raw_arguments.next();
    if raw_arguments.next().is_some_and(|command| command == OsStr::new("hook")) {
        let arguments = raw_arguments.collect::<Vec<_>>();
        return hook::run(&arguments);
    }
    let mut root = root_command();
    let matches = root.clone().get_matches();

    let result = match matches.subcommand() {
        Some(("init", arguments)) => init::run(arguments),
        Some(("agents", arguments)) => agents::run(arguments),
        Some(("messages", arguments)) => messages::run(arguments),
        Some(("authorship", arguments)) => authorship::run(arguments),
        Some(("config", arguments)) => config::run(arguments),
        Some(("delete", arguments)) => delete::run_shorthand(arguments),
        Some(("integrate", arguments)) => integrate::run(arguments),
        Some(("notes", arguments)) => notes::run(arguments),
        Some(("provenance", arguments)) => provenance::run(arguments),
        Some(("overview", _)) => overview::run(),
        Some(("publish", arguments)) => publish::run_shorthand(arguments),
        Some(("recall", arguments)) => recall::run(arguments),
        Some(("rename", arguments)) => rename::run_shorthand(arguments),
        Some(("skills", arguments)) => skills::run(arguments),
        Some(("status", arguments)) => status::run(arguments),
        Some(("finish", arguments)) => finish::run_shorthand(arguments),
        Some(("update", arguments)) => update::run(None, arguments, false),
        Some(("rebase", arguments)) => update::run(None, arguments, true),
        Some(("version", _)) => {
            version::run();
            Ok(())
        }
        Some(("worktree", arguments)) => worktree::run(arguments),
        None => {
            let _ = root.print_help();
            println!();
            Ok(())
        }
        Some((branch_type, arguments)) => topic::run(branch_type, arguments),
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
    let mut root = Command::new("git-flow")
        .about("An AI-first git-flow workflow CLI")
        .long_about(
            "git-flow-ai is an AI-first reimplementation of git-flow in Rust with an \
             opinionated default workflow.\n\n\
             It provides commands for working with Git branches according to the git-flow model.",
        )
        .subcommand(init::command())
        .subcommand(agents::command())
        .subcommand(messages::command())
        .subcommand(authorship::command())
        .subcommand(config::command())
        .subcommand(delete::shorthand_command())
        .subcommand(integrate::command())
        .subcommand(notes::command())
        .subcommand(provenance::command())
        .subcommand(finish::shorthand_command())
        .subcommand(overview::command())
        .subcommand(publish::shorthand_command())
        .subcommand(recall::command())
        .subcommand(rename::shorthand_command())
        .subcommand(skills::command())
        .subcommand(status::command())
        .subcommand(update::command())
        .subcommand(update::rebase_command())
        .subcommand(version::command());
    root = root.subcommand(worktree::command());
    for branch_command in topic::commands() {
        root = root.subcommand(branch_command);
    }
    root
}
