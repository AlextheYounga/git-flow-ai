use clap::{Arg, ArgMatches, Command};

use crate::errors::FlowError;

use super::common::{
    canonical_branch_name, load_config_for_edit, persist_config, remove_branch_section, shared_arg,
};

pub(super) fn command() -> Command {
    Command::new("delete")
        .about("Delete base branch or topic branch type configuration")
        .subcommand(
            Command::new("base")
                .about("Delete a base branch configuration, keeping the Git branch")
                .arg(Arg::new("name").required(true))
                .arg(shared_arg()),
        )
        .subcommand(
            Command::new("topic")
                .about("Delete a topic branch type configuration")
                .arg(Arg::new("name").required(true))
                .arg(shared_arg()),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("base", arguments)) => delete_base(arguments),
        Some(("topic", arguments)) => delete_topic(arguments),
        None => {
            let mut command = command();
            command
                .print_help()
                .map_err(|error| FlowError::git("print config delete help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered config delete type: {name}"
        ))),
    }
}

fn delete_base(matches: &ArgMatches) -> Result<(), FlowError> {
    let name = value(matches, "name");
    let shared = matches.get_flag("shared");
    let (directory, repo, mut config) = load_config_for_edit(shared)?;
    let canonical_name = canonical_branch_name(&config, name)?;
    let branch = config
        .branches
        .get(&canonical_name)
        .expect("resolved branch is present in the configuration");
    if branch.branch_type != "base" {
        return Err(FlowError::InvalidInput(format!(
            "unknown branch type: {}",
            branch.branch_type
        )));
    }
    if let Some((dependent, _)) = config.branches.iter().find(|(_, candidate)| {
        candidate.parent.eq_ignore_ascii_case(&canonical_name)
            || candidate.start_point.eq_ignore_ascii_case(&canonical_name)
    }) {
        return Err(FlowError::BranchHasDependents {
            branch: canonical_name,
            dependent: dependent.clone(),
        });
    }

    remove_branch_section(&directory, &repo, &canonical_name, shared)
        .map_err(|error| FlowError::git("remove branch config", error))?;
    config.branches.remove(&canonical_name);
    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Deleted base branch configuration: {canonical_name}");
    println!("Note: Git branch was not deleted");
    Ok(())
}

fn delete_topic(matches: &ArgMatches) -> Result<(), FlowError> {
    let name = value(matches, "name");
    let shared = matches.get_flag("shared");
    let (directory, repo, mut config) = load_config_for_edit(shared)?;
    let canonical_name = canonical_branch_name(&config, name)?;
    let branch = config
        .branches
        .get(&canonical_name)
        .expect("resolved branch is present in the configuration");
    if branch.branch_type != "topic" {
        return Err(FlowError::InvalidInput(format!(
            "unknown branch type: {}",
            branch.branch_type
        )));
    }

    remove_branch_section(&directory, &repo, &canonical_name, shared)
        .map_err(|error| FlowError::git("remove branch config", error))?;
    config.branches.remove(&canonical_name);
    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Deleted topic branch type: {canonical_name}");
    Ok(())
}

fn value<'a>(matches: &'a ArgMatches, name: &str) -> &'a str {
    matches.get_one::<String>(name).map_or("", String::as_str)
}
