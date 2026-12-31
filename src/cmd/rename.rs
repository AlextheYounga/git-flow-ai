use clap::{Arg, ArgMatches, Command};

use crate::{
    config,
    errors::FlowError,
    git::{self, Repo},
    worktree,
};

pub(super) fn command(branch_type: &str) -> Command {
    build_command(format!("Rename a {branch_type} branch"), true)
}

pub(super) fn shorthand_command() -> Command {
    build_command("Rename the current topic branch".to_owned(), false)
}

fn build_command(about: String, include_old_name: bool) -> Command {
    let command = Command::new("rename").about(about);
    let command = if include_old_name {
        command.arg(
            Arg::new("old-name")
                .index(1)
                .required(true)
                .value_name("OLD_NAME")
                .help("Current branch name"),
        )
    } else {
        command
    };
    command.arg(
        Arg::new("new-name")
            .index(if include_old_name { 2 } else { 1 })
            .required(true)
            .value_name("NEW_NAME")
            .help("Replacement branch name"),
    )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    run_with_branch_type(Some(branch_type), matches)
}

pub(super) fn run_shorthand(matches: &ArgMatches) -> Result<(), FlowError> {
    run_with_branch_type(None, matches)
}

fn run_with_branch_type(branch_type: Option<&str>, matches: &ArgMatches) -> Result<(), FlowError> {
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
    let is_shorthand = branch_type.is_none();
    let branch_type = match branch_type {
        Some(branch_type) => branch_type.to_owned(),
        None => super::topic::detect_current_branch_type(&repo, &config)?,
    };
    let branch_config = config
        .branches
        .get(&branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let current_branch = if is_shorthand {
        Some(
            repo.current_branch()
                .map_err(|error| FlowError::git("get current branch", error))?
                .filter(|branch| !branch.is_empty() && branch != "HEAD")
                .ok_or_else(|| FlowError::InvalidInput("no current branch".to_owned()))?,
        )
    } else {
        None
    };
    let old_name = match current_branch.as_deref() {
        Some(branch) => branch.strip_prefix(&branch_config.prefix).ok_or_else(|| {
            FlowError::InvalidInput(format!(
                "current branch '{branch}' is not a {branch_type} branch"
            ))
        })?,
        None => matches
            .get_one::<String>("old-name")
            .expect("required by the typed command"),
    };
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

    let note_anchor = repo
        .note_anchor(&old_branch, &branch_config.parent)
        .map_err(|error| FlowError::git("find branch note anchor", error))?;
    repo.rename_branch(&old_branch, &new_branch)
        .map_err(|error| {
            FlowError::git(
                format!("rename branch '{old_branch}' to '{new_branch}'"),
                error,
            )
        })?;
    let old_marker = worktree::marker_key(&old_branch);
    let new_marker = worktree::marker_key(&new_branch);
    if let Err(error) = git::move_config_local(&directory, &old_marker, &new_marker) {
        eprintln!("Warning: Failed to move config {old_marker} to {new_marker}: {error}");
    }
    let old_key = git::base_branch_key(&old_branch);
    let new_key = git::base_branch_key(&new_branch);
    if let Err(error) = git::move_config_local(&directory, &old_key, &new_key) {
        eprintln!("Warning: Failed to move config {old_key} to {new_key}: {error}");
    }
    repo.rename_note_anchor(&note_anchor, &new_branch)
        .map_err(|error| FlowError::git("record renamed branch note anchor", error))?;
    println!("Renamed branch '{old_branch}' to '{new_branch}'");
    Ok(())
}
