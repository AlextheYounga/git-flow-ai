use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    config,
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

pub(super) fn command(branch_type: &str) -> Command {
    Command::new("publish")
        .about(format!("Publish a {branch_type} branch to the remote"))
        .arg(
            Arg::new("name")
                .index(1)
                .value_name("NAME")
                .help("Branch name; defaults to the current branch"),
        )
        .arg(
            Arg::new("push-option")
                .short('o')
                .long("push-option")
                .action(ArgAction::Append)
                .value_name("OPTION")
                .help("Push option to transmit to the server (repeatable)"),
        )
        .arg(
            Arg::new("no-push-option")
                .long("no-push-option")
                .action(ArgAction::SetTrue)
                .help("Do not send configured or command-line push options"),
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

    let (full_branch_name, short_name) = match matches
        .get_one::<String>("name")
        .map(String::as_str)
        .filter(|name| !name.is_empty())
    {
        Some(name)
            if !branch_config.prefix.is_empty() && name.starts_with(&branch_config.prefix) =>
        {
            (
                name.to_owned(),
                name.strip_prefix(&branch_config.prefix)
                    .unwrap_or(name)
                    .to_owned(),
            )
        }
        Some(name) => (format!("{}{name}", branch_config.prefix), name.to_owned()),
        None => {
            let current_branch = repo
                .current_branch()
                .map_err(|error| FlowError::git("get current branch", error))?
                .ok_or_else(|| {
                    FlowError::External("cannot publish without a current branch".to_owned())
                })?;
            if !branch_config.prefix.is_empty()
                && !current_branch.starts_with(&branch_config.prefix)
            {
                return Err(FlowError::External(format!(
                    "current branch '{current_branch}' is not a {branch_type} branch"
                )));
            }
            let short_name = current_branch
                .strip_prefix(&branch_config.prefix)
                .unwrap_or(&current_branch)
                .to_owned();
            (current_branch, short_name)
        }
    };

    if !repo
        .branch_exists(&full_branch_name)
        .map_err(|error| FlowError::git("check local branch", error))?
    {
        return Err(FlowError::LocalBranchNotFound(full_branch_name));
    }
    if !repo
        .remote_exists(&config.remote)
        .map_err(|error| FlowError::git("check configured remote", error))?
    {
        return Err(FlowError::RemoteNotConfigured {
            remote: config.remote,
            operation: "publish branch".to_owned(),
        });
    }

    let push_options = resolve_push_options(&directory, branch_type, matches);
    println!("Fetching from '{}'...", config.remote);
    if let Err(error) = repo.fetch(&config.remote) {
        eprintln!("Warning: Could not fetch from '{}': {error}", config.remote);
    }

    let remote_ref = format!("refs/remotes/{}/{full_branch_name}", config.remote);
    if repo
        .ref_exists(&remote_ref)
        .map_err(|error| FlowError::git("check remote branch", error))?
    {
        return Err(FlowError::RemoteBranchExists {
            remote: config.remote,
            branch: full_branch_name,
        });
    }

    println!(
        "Publishing '{}' to '{}'...",
        full_branch_name, config.remote
    );
    repo.push_branch(&config.remote, &full_branch_name, &push_options)
        .map_err(|error| {
            FlowError::git(
                format!("push branch '{}' to '{}'", full_branch_name, config.remote),
                error,
            )
        })?;
    println!(
        "Successfully published '{}' to '{}/{}'",
        full_branch_name, config.remote, full_branch_name
    );
    println!("Other team members can now track this branch with:");
    println!("    git flow {branch_type} track {short_name}");
    Ok(())
}

fn resolve_push_options(
    directory: &std::path::Path,
    branch_type: &str,
    matches: &ArgMatches,
) -> Vec<String> {
    if matches.get_flag("no-push-option") {
        return Vec::new();
    }

    let key = format!("gitflow.{branch_type}.publish.push-option");
    let mut options =
        git::read_config_values(directory, &key, &ConfigScope::Default).unwrap_or_default();
    if let Some(cli_options) = matches.get_many::<String>("push-option") {
        options.extend(cli_options.cloned());
    }
    options
}
