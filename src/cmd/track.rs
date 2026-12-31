use clap::{Arg, ArgMatches, Command};

use crate::{
    config,
    errors::FlowError,
    git::Repo,
    hooks::{self, HookAction, HookContext},
};

pub(super) fn command(branch_type: &str) -> Command {
    Command::new("track")
        .about(format!("Track a remote {branch_type} branch"))
        .arg(
            Arg::new("name")
                .index(1)
                .value_name("NAME")
                .help("Name of the remote branch to track"),
        )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    let initialized = config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?;
    if !initialized {
        return Err(FlowError::NotInitialized);
    }

    let name = matches.get_one::<String>("name").map_or("", String::as_str);
    if name.is_empty() {
        return Err(FlowError::InvalidInput(
            "branch name cannot be empty".to_owned(),
        ));
    }

    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let full_branch_name =
        if branch_config.prefix.is_empty() || name.starts_with(&branch_config.prefix) {
            name.to_owned()
        } else {
            format!("{}{name}", branch_config.prefix)
        };

    if repo
        .branch_exists(&full_branch_name)
        .map_err(|error| FlowError::git("check local branch", error))?
    {
        return Err(FlowError::BranchExists(full_branch_name));
    }
    if !repo
        .remote_exists(&config.remote)
        .map_err(|error| FlowError::git("check configured remote", error))?
    {
        return Err(FlowError::RemoteNotConfigured {
            remote: config.remote,
            operation: "track branch".to_owned(),
        });
    }

    let short_name = name
        .strip_prefix(&branch_config.prefix)
        .unwrap_or(name)
        .to_owned();
    let hook_context = HookContext::for_topic_branch(
        branch_type,
        &short_name,
        &full_branch_name,
        &branch_config.parent,
        &config.remote,
    );
    hooks::with_hooks(&repo, HookAction::Track, hook_context, || {
        println!("Fetching from '{}'...", config.remote);
        repo.fetch(&config.remote).map_err(FlowError::External)?;

        let remote_ref = format!("refs/remotes/{}/{full_branch_name}", config.remote);
        if !repo
            .ref_exists(&remote_ref)
            .map_err(|error| FlowError::git("check remote branch", error))?
        {
            return Err(FlowError::RemoteBranchNotFound {
                remote: config.remote.clone(),
                branch: full_branch_name.clone(),
            });
        }

        println!("Setting up tracking branch for '{full_branch_name}'...");
        repo.create_tracking_branch(&full_branch_name, &config.remote, &full_branch_name)
            .map_err(|error| {
                FlowError::git(
                    format!("create tracking branch '{full_branch_name}'"),
                    error,
                )
            })?;
        if repo
            .has_note_anchor_candidate(&full_branch_name, &branch_config.parent)
            .map_err(|error| FlowError::git("find tracked branch note anchor", error))?
        {
            repo.fetch_notes(&config.remote).map_err(|error| {
                FlowError::External(format!(
                    "branch tracked, but notes synchronization failed: {error}"
                ))
            })?;
        }
        println!(
            "Successfully created tracking branch '{full_branch_name}' from '{}/{}'",
            config.remote, full_branch_name
        );
        Ok(())
    })
}
