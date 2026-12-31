use clap::{Arg, ArgMatches, Command};

use crate::{
    config,
    errors::FlowError,
    git::{self, Repo},
};

pub(super) fn command(branch_type: &str) -> Command {
    Command::new("rename")
        .about(format!("Rename a {branch_type} branch"))
        .arg(
            Arg::new("old-name")
                .index(1)
                .required(true)
                .value_name("OLD_NAME")
                .help("Current branch name"),
        )
        .arg(
            Arg::new("new-name")
                .index(2)
                .required(true)
                .value_name("NEW_NAME")
                .help("Replacement branch name"),
        )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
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
    let old_name = matches
        .get_one::<String>("old-name")
        .expect("required by the command");
    let new_name = matches
        .get_one::<String>("new-name")
        .expect("required by the command");
    let old_branch = format!("{}{old_name}", branch_config.prefix);
    let new_branch = format!("{}{new_name}", branch_config.prefix);

    if !repo
        .branch_exists(&old_branch)
        .map_err(|error| FlowError::git("check source branch", error))?
    {
        return Err(FlowError::BranchNotFound(old_branch));
    }
    if repo
        .branch_exists(&new_branch)
        .map_err(|error| FlowError::git("check destination branch", error))?
    {
        return Err(FlowError::git(
            "rename branch",
            format!("branch '{new_branch}' already exists"),
        ));
    }

    repo.rename_branch(&old_branch, &new_branch)
        .map_err(|error| {
            FlowError::git(
                format!("rename branch '{old_branch}' to '{new_branch}'"),
                error,
            )
        })?;
    let old_key = git::base_branch_key(&old_branch);
    let new_key = git::base_branch_key(&new_branch);
    if let Err(error) = git::move_config_local(&directory, &old_key, &new_key) {
        eprintln!("Warning: Failed to move config {old_key} to {new_key}: {error}");
    }
    println!("Renamed branch '{old_branch}' to '{new_branch}'");
    Ok(())
}
