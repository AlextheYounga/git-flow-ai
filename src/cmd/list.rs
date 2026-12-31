use clap::{ArgMatches, Command};

use crate::{config, errors::FlowError, git::Repo};

pub(super) fn command(branch_type: &str) -> Command {
    Command::new("list").about(format!("List all {branch_type} branches"))
}

pub(super) fn run(branch_type: &str, _matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    if !config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        return Err(FlowError::NotInitialized);
    }

    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let branches = repo
        .local_branches()
        .map_err(|error| FlowError::git("list branches", error))?;
    let topic_branches: Vec<_> = branches
        .iter()
        .filter_map(|branch| branch.strip_prefix(&branch_config.prefix))
        .collect();

    if topic_branches.is_empty() {
        println!("No {branch_type} branches found");
        return Ok(());
    }

    let mut characters = branch_type.chars();
    let heading = characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + characters.as_str()
    });
    println!("{heading} branches:");
    for branch in topic_branches {
        println!("  {branch}");
    }
    Ok(())
}
