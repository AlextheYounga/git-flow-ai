use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    config,
    errors::FlowError,
    git::{self, ConfigScope, Repo},
    hooks::{self, HookAction, HookContext},
};

use super::worktree_cleanup::{self, WorktreeCleanupOptions};

pub(super) fn command(branch_type: &str) -> Command {
    build_command(format!("Delete a {branch_type} branch"), true)
}

pub(super) fn shorthand_command() -> Command {
    build_command(
        "Delete the current or specified topic branch".to_owned(),
        false,
    )
}

fn build_command(about: String, require_name: bool) -> Command {
    Command::new("delete")
        .about(about)
        .arg(
            Arg::new("name")
                .index(1)
                .required(require_name)
                .value_name("NAME")
                .help("Name of the branch to delete"),
        )
        .arg(
            Arg::new("force")
                .short('f')
                .long("force")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-force")
                .help("Force delete even if the branch has unmerged changes"),
        )
        .arg(
            Arg::new("no-force")
                .long("no-force")
                .action(ArgAction::SetTrue)
                .help("Do not force delete, overriding configured defaults"),
        )
        .arg(
            Arg::new("remote")
                .short('r')
                .long("remote")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-remote")
                .help("Delete the remote tracking branch too"),
        )
        .arg(
            Arg::new("no-remote")
                .long("no-remote")
                .action(ArgAction::SetTrue)
                .help("Keep the remote branch, overriding configured defaults"),
        )
        .arg(
            Arg::new("fetch")
                .long("fetch")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-fetch")
                .help("Fetch from the configured remote before deleting"),
        )
        .arg(
            Arg::new("no-fetch")
                .long("no-fetch")
                .action(ArgAction::SetTrue)
                .help("Do not fetch before deleting"),
        )
        .arg(
            Arg::new("keep-worktree")
                .long("keep-worktree")
                .action(ArgAction::SetTrue)
                .help("Keep the branch's worktree by detaching it"),
        )
        .arg(
            Arg::new("force-worktree")
                .short('W')
                .long("force-worktree")
                .action(ArgAction::SetTrue)
                .help("Remove a managed worktree even with uncommitted or untracked changes"),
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
    let requested_name = matches
        .try_get_one::<String>("name")
        .ok()
        .flatten()
        .filter(|name| !name.is_empty());
    let branch_type = match branch_type {
        Some(branch_type) => branch_type.to_owned(),
        None => match requested_name {
            Some(name) => super::topic::detect_type_from_branch_name(name, &config)?,
            None => super::topic::detect_current_branch_type(&repo, &config)?,
        },
    };
    let branch_type = branch_type.as_str();
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let (full_branch, name) = match requested_name {
        Some(name) if name.starts_with(&branch_config.prefix) => (
            name.clone(),
            name.strip_prefix(&branch_config.prefix)
                .unwrap_or(name)
                .to_owned(),
        ),
        Some(name) => (format!("{}{name}", branch_config.prefix), name.clone()),
        None => {
            let current = repo
                .current_branch()
                .map_err(|error| FlowError::git("get current branch", error))?
                .filter(|branch| !branch.is_empty() && branch != "HEAD")
                .ok_or_else(|| FlowError::InvalidInput("no current branch".to_owned()))?;
            if !current.starts_with(&branch_config.prefix) {
                return Err(FlowError::InvalidInput(format!(
                    "current branch '{current}' is not a {branch_type} branch"
                )));
            }
            let name = current
                .strip_prefix(&branch_config.prefix)
                .unwrap_or(&current)
                .to_owned();
            (current, name)
        }
    };
    if !repo
        .branch_exists(&full_branch)
        .map_err(|error| FlowError::git("check branch", error))?
    {
        return Err(FlowError::BranchNotFound(full_branch));
    }

    let force_key = format!("gitflow.{branch_type}.delete.force");
    let force = resolve_flag(
        matches,
        "force",
        "no-force",
        configured_bool(&directory, &force_key),
    );
    let remote_key = format!("gitflow.branch.{branch_type}.deleteRemote");
    let delete_remote = resolve_flag(
        matches,
        "remote",
        "no-remote",
        configured_bool(&directory, &remote_key),
    );
    let fetch_key = format!("gitflow.{branch_type}.delete.fetch");
    let should_fetch = resolve_flag(
        matches,
        "fetch",
        "no-fetch",
        configured_bool(&directory, &fetch_key),
    );
    let hook_context = HookContext::for_topic_branch(
        branch_type,
        &name,
        &full_branch,
        &branch_config.parent,
        &config.remote,
    );
    let worktree_options = WorktreeCleanupOptions {
        keep: matches.get_flag("keep-worktree"),
        force: matches.get_flag("force-worktree"),
    };
    let (repo, redirected) = worktree_cleanup::redirect_preferring_parent_worktree(
        &repo,
        &full_branch,
        &branch_config.parent,
    )?;
    hooks::with_hooks(&repo, HookAction::Delete, hook_context, || {
        if delete_remote
            && !repo
                .remote_exists(&config.remote)
                .map_err(|error| FlowError::git("check configured remote", error))?
        {
            return Err(FlowError::RemoteNotConfigured {
                remote: config.remote.clone(),
                operation: "delete remote branch".to_owned(),
            });
        }

        worktree_cleanup::preflight(&repo, &full_branch, worktree_options)?;

        let current_branch = repo
            .current_branch()
            .map_err(|error| FlowError::git("get current branch", error))?;
        if current_branch.as_deref() == Some(&full_branch)
            || (redirected && current_branch.as_deref() != Some(&branch_config.parent))
        {
            if branch_config.parent.is_empty() {
                return Err(FlowError::git(
                    "delete branch",
                    "cannot delete the current branch without a parent branch configured",
                ));
            }
            repo.checkout(&branch_config.parent).map_err(|error| {
                FlowError::git(
                    format!("checkout parent branch '{}'", branch_config.parent),
                    error,
                )
            })?;
        }

        super::sync_preflight::run(
            &repo,
            super::sync_preflight::SyncPreflightRequest {
                remote: &config.remote,
                branch_type,
                topic_branch: &full_branch,
                short_name: &name,
                parent_branch: &branch_config.parent,
                operation: "delete",
                should_fetch,
                force,
                tolerate_topic_ahead: true,
                fetch_failure_nonfatal: true,
                fast_forward_parent: true,
                check_parent_sync: false,
            },
        )?;

        if !force {
            let merge_target = match repo
                .tracking_branch(&full_branch)
                .map_err(|error| FlowError::git("find branch upstream", error))?
            {
                Some(tracking) => tracking,
                None => repo
                    .current_branch()
                    .map_err(|error| FlowError::git("get current branch", error))?
                    .ok_or_else(|| FlowError::git("get current branch", "no current branch"))?,
            };
            if !repo
                .is_ancestor(&full_branch, &merge_target)
                .map_err(|error| FlowError::git("check whether branch is merged", error))?
            {
                return Err(FlowError::git(
                    format!("delete branch '{full_branch}'"),
                    format!(
                        "the branch is not fully merged into '{merge_target}'; use --force to delete it anyway"
                    ),
                ));
            }
        }

        let repo = worktree_cleanup::free(&repo, &full_branch, worktree_options, None)?;
        repo.delete_branch(&full_branch, force)
            .map_err(|error| FlowError::git(format!("delete branch '{full_branch}'"), error))?;
        if delete_remote {
            if repo
                .remote_branch_exists(&config.remote, &full_branch)
                .map_err(|error| FlowError::git("check remote branch", error))?
            {
                repo.delete_remote_branch(&config.remote, &full_branch)
                    .map_err(|error| {
                        FlowError::git(format!("delete remote branch '{full_branch}'"), error)
                    })?;
                println!("Deleted branch {full_branch} and its remote tracking branch");
            } else {
                println!("Deleted branch {full_branch} (no remote tracking branch found)");
            }
        } else {
            println!("Deleted branch {full_branch}");
        }

        let base_key = git::base_branch_key(&full_branch);
        if let Err(error) = git::unset_config_if_present(repo.work_tree(), &base_key) {
            eprintln!("Warning: Failed to clean up base config: {error}");
        }
        Ok(())
    })
}

fn configured_bool(directory: &std::path::Path, key: &str) -> bool {
    git::read_config(directory, key, &ConfigScope::Default)
        .ok()
        .flatten()
        .is_some_and(|value| config::parse_bool(&value))
}

fn resolve_flag(matches: &ArgMatches, positive: &str, negative: &str, configured: bool) -> bool {
    if matches.get_flag(negative) {
        false
    } else if matches.get_flag(positive) {
        true
    } else {
        configured
    }
}
