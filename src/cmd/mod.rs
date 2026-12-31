mod checkout;
mod completion;
mod config;
mod delete;
mod finish;
mod init;
mod integrate;
mod list;
mod merge_preflight;
mod merge_workflow;
mod notes;
mod overview;
mod publish;
mod recall;
mod release;
mod rename;
mod shell_init;
mod start;
mod sync_preflight;
mod topic;
mod track;
mod update;
mod version;
mod worktree;
mod worktree_cleanup;

use std::process::ExitCode;

use clap::{Arg, ArgAction, Command};

pub fn execute() -> ExitCode {
    let mut root = root_command();
    let matches = root.clone().get_matches();

    let result = match matches.subcommand() {
        Some(("init", arguments)) => init::run(arguments),
        Some(("config", arguments)) => config::run(arguments),
        Some(("completion", arguments)) => completion::run(arguments, &mut root),
        Some(("delete", arguments)) => delete::run_shorthand(arguments),
        Some(("integrate", arguments)) => integrate::run(arguments),
        Some(("notes", arguments)) => notes::run(arguments),
        Some(("overview", _)) => overview::run(),
        Some(("publish", arguments)) => publish::run_shorthand(arguments),
        Some(("recall", arguments)) => recall::run(arguments),
        Some(("rename", arguments)) => rename::run_shorthand(arguments),
        Some(("shell-init", arguments)) => shell_init::run(arguments),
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
        .about("git-flow-next is a modern reimplementation of git-flow")
        .long_about(
            "git-flow-next is a modern reimplementation of git-flow in Rust with an \
             opinionated default workflow.\n\n\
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
        .subcommand(completion::command())
        .subcommand(delete::shorthand_command())
        .subcommand(integrate::command())
        .subcommand(notes::command())
        .subcommand(finish::shorthand_command())
        .subcommand(overview::command())
        .subcommand(publish::shorthand_command())
        .subcommand(recall::command())
        .subcommand(rename::shorthand_command())
        .subcommand(shell_init::command())
        .subcommand(update::command())
        .subcommand(update::rebase_command())
        .subcommand(version::command());
    root = root.subcommand(worktree::command());
    for branch_command in topic::commands() {
        root = root.subcommand(branch_command);
    }
    root
}
