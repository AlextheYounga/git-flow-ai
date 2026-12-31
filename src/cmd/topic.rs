use std::collections::BTreeSet;

use clap::{ArgMatches, Command};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::Repo,
};

use super::{checkout, delete, finish, list, publish, rename, start, track, update};

pub(super) fn commands() -> Vec<Command> {
    let mut branch_types = BTreeSet::new();
    if let Ok(directory) = std::env::current_dir()
        && let Ok(repo) = Repo::open(&directory)
    {
        let config = config::load_config(&directory).unwrap_or_else(|_| config::default_config());
        branch_types.extend(topic_types(&config));

        let shared_path = repo.work_tree().join(".gitflow");
        if shared_path.is_file()
            && let Ok(shared) = config::load_shared(&directory, &shared_path)
        {
            branch_types.extend(topic_types(&shared));
        }
    }
    if branch_types.is_empty() {
        branch_types = topic_types(&config::default_config());
    }

    branch_types.into_iter().map(branch_command).collect()
}

fn topic_types(config: &Config) -> BTreeSet<String> {
    config
        .branches
        .iter()
        .filter(|(_, branch)| branch.branch_type == "topic")
        .map(|(name, _)| name.clone())
        .collect()
}

fn branch_command(branch_type: String) -> Command {
    Command::new(branch_type.clone())
        .about(format!("Manage {branch_type} branches"))
        .subcommand(start::command(&branch_type))
        .subcommand(publish::command(&branch_type))
        .subcommand(track::command(&branch_type))
        .subcommand(checkout::command(&branch_type))
        .subcommand(list::command(&branch_type))
        .subcommand(rename::command(&branch_type))
        .subcommand(delete::command(&branch_type))
        .subcommand(finish::command(&branch_type))
        .subcommand(update::topic_command(&branch_type))
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("start", arguments)) => start::run(branch_type, arguments),
        Some(("publish", arguments)) => publish::run(branch_type, arguments),
        Some(("track", arguments)) => track::run(branch_type, arguments),
        Some(("checkout", arguments)) => checkout::run(branch_type, arguments),
        Some(("list", arguments)) => list::run(branch_type, arguments),
        Some(("rename", arguments)) => rename::run(branch_type, arguments),
        Some(("delete", arguments)) => delete::run(branch_type, arguments),
        Some(("finish", arguments)) => finish::run(branch_type, arguments),
        Some(("update", arguments)) => update::run(Some(branch_type), arguments, false),
        None => {
            let mut command = branch_command(branch_type.to_owned());
            command
                .print_help()
                .map_err(|error| FlowError::git("print branch help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered branch command: {name}"
        ))),
    }
}
