use std::collections::BTreeSet;
use std::io::{self, Write};

use clap::{ArgMatches, Command};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::Repo,
};

use super::{checkout, delete, finish, list, publish, release, rename, start, track, update};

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

pub(super) fn detect_current_branch_type(
    repo: &Repo,
    config: &Config,
) -> Result<String, FlowError> {
    let current = repo
        .current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?
        .filter(|branch| !branch.is_empty() && branch != "HEAD")
        .ok_or_else(|| FlowError::InvalidInput("no current branch".to_owned()))?;
    match current_branch_type(&current, config)? {
        Some(branch_type) => Ok(branch_type),
        None => Err(FlowError::InvalidInput(format!(
            "current branch '{current}' is not a valid topic branch (use explicit command, e.g., git flow feature finish)"
        ))),
    }
}

pub(super) fn current_branch_type(
    current: &str,
    config: &Config,
) -> Result<Option<String>, FlowError> {
    let matches = config
        .branches
        .iter()
        .filter(|(_, branch)| branch.branch_type == "topic" && current.starts_with(&branch.prefix))
        .map(|(branch_type, _)| branch_type.clone())
        .collect::<Vec<_>>();

    match matches.as_slice() {
        [branch_type] => Ok(Some(branch_type.clone())),
        [] => Ok(None),
        _ => {
            println!(
                "Ambiguous branch '{current}' matches multiple types: {}",
                matches.join(", ")
            );
            print!("Use explicit command? [Y/n]: ");
            io::stdout()
                .flush()
                .map_err(|error| FlowError::git("write confirmation prompt", error.to_string()))?;
            let mut response = String::new();
            io::stdin()
                .read_line(&mut response)
                .map_err(|error| FlowError::git("read confirmation", error.to_string()))?;
            if response.trim().eq_ignore_ascii_case("n") {
                Err(FlowError::External("operation cancelled".to_owned()))
            } else {
                Err(FlowError::InvalidInput(
                    "please use explicit command (e.g., git flow feature finish)".to_owned(),
                ))
            }
        }
    }
}

pub(super) fn detect_type_from_branch_name(
    full_name: &str,
    config: &Config,
) -> Result<String, FlowError> {
    match type_for_branch_name(full_name, config)? {
        Some(branch_type) => Ok(branch_type),
        None => Err(FlowError::InvalidInput(format!(
            "branch '{full_name}' is not a valid topic branch"
        ))),
    }
}

pub(super) fn type_for_branch_name(
    full_name: &str,
    config: &Config,
) -> Result<Option<String>, FlowError> {
    let matches = config
        .branches
        .iter()
        .filter(|(_, branch)| {
            branch.branch_type == "topic" && full_name.starts_with(&branch.prefix)
        })
        .map(|(branch_type, _)| branch_type.clone())
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [branch_type] => Ok(Some(branch_type.clone())),
        [] => Ok(None),
        _ => Err(FlowError::InvalidInput(format!(
            "ambiguous branch '{full_name}' matches multiple topic types"
        ))),
    }
}

fn branch_command(branch_type: String) -> Command {
    let mut command = Command::new(branch_type.clone())
        .about(format!("Manage {branch_type} branches"))
        .subcommand(start::command(&branch_type))
        .subcommand(publish::command(&branch_type))
        .subcommand(track::command(&branch_type))
        .subcommand(checkout::command(&branch_type))
        .subcommand(list::command(&branch_type))
        .subcommand(rename::command(&branch_type))
        .subcommand(delete::command(&branch_type))
        .subcommand(finish::command(&branch_type))
        .subcommand(update::topic_command(&branch_type));
    if branch_type == "release" {
        command = command.subcommand(release::command());
    }
    command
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
        Some(("ship", arguments)) if branch_type == "release" => release::run(arguments),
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
