use clap::{Arg, ArgAction, ArgMatches, Command};
use std::path;

use crate::{
    authorship,
    errors::FlowError,
    git::{self, ConfigScope},
    hooks::{self, HookAction, HookContext},
    prompts::capture_branch,
    workspace::Workspace,
};

pub(in crate::cmd) fn command(branch_type: &str) -> Command {
    build_command(format!("Publish a {branch_type} branch to the remote"), true)
}

pub(in crate::cmd) fn shorthand_command() -> Command {
    build_command("Publish the current topic branch to the remote".to_owned(), false)
}

fn build_command(about: String, include_name: bool) -> Command {
    let command = Command::new("publish").about(about);
    let command = if include_name {
        command.arg(Arg::new("name").index(1).value_name("NAME").help("Branch name; defaults to the current branch"))
    } else {
        command
    };
    command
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

pub(in crate::cmd) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    run_with_branch_type(Some(branch_type), matches)
}

pub(in crate::cmd) fn run_shorthand(matches: &ArgMatches) -> Result<(), FlowError> {
    run_with_branch_type(None, matches)
}

fn run_with_branch_type(requested_type: Option<&str>, matches: &ArgMatches) -> Result<(), FlowError> {
    let Workspace { directory, repo, config } = Workspace::open_initialized()?;
    let is_shorthand = requested_type.is_none();
    let branch_type = match requested_type {
        Some(branch_type) => branch_type.to_owned(),
        None => super::topic::detect_current_branch_type(&repo, &config)?,
    };
    let branch_config = config
        .topic_branch(&branch_type)
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;

    let requested_name = if is_shorthand {
        None
    } else {
        matches.get_one::<String>("name").map(String::as_str).filter(|name| !name.is_empty())
    };
    let (full_branch_name, short_name) = match requested_name {
        Some(name) if !branch_config.prefix.is_empty() && name.starts_with(&branch_config.prefix) => {
            (name.to_owned(), branch_config.short_name(name).to_owned())
        }
        Some(name) => (branch_config.full_name(name), name.to_owned()),
        None => {
            let current_branch = repo
                .current_branch()
                .map_err(|error| FlowError::git("get current branch", error))?
                .ok_or_else(|| FlowError::External("cannot publish without a current branch".to_owned()))?;
            if !branch_config.prefix.is_empty() && !current_branch.starts_with(&branch_config.prefix) {
                return Err(FlowError::External(format!(
                    "current branch '{current_branch}' is not a {branch_type} branch"
                )));
            }
            let short_name = branch_config.short_name(&current_branch).to_owned();
            (current_branch, short_name)
        }
    };

    if !repo.branch_exists(&full_branch_name).map_err(|error| FlowError::git("check local branch", error))? {
        return Err(FlowError::LocalBranchNotFound(full_branch_name));
    }
    if !repo.remote_exists(&config.remote).map_err(|error| FlowError::git("check configured remote", error))? {
        return Err(FlowError::RemoteNotConfigured { remote: config.remote, operation: "publish branch".to_owned() });
    }

    let push_options = resolve_push_options(&directory, &branch_type, matches);
    let hook_context = HookContext::for_topic_branch(
        &branch_type,
        &short_name,
        &full_branch_name,
        &branch_config.parent,
        &config.remote,
    );
    hooks::with_hooks(&repo, HookAction::Publish, &hook_context, || {
        println!("Fetching remote branches from '{}'...", config.remote);
        if let Err(error) = repo.fetch(&config.remote) {
            eprintln!("Warning: Could not fetch remote branches from '{}': {error}", config.remote);
        }

        let remote_ref = format!("refs/remotes/{}/{full_branch_name}", config.remote);
        if repo.ref_exists(&remote_ref).map_err(|error| FlowError::git("check remote branch", error))? {
            return Err(FlowError::RemoteBranchExists {
                remote: config.remote.clone(),
                branch: full_branch_name.clone(),
            });
        }

        let has_note_candidate = repo
            .has_note_anchor_candidate(&full_branch_name, &branch_config.parent)
            .map_err(|error| FlowError::git("find branch note anchor", error))?;
        let has_note_anchor = if has_note_candidate {
            println!("Fetching notes from '{}'...", config.remote);
            repo.fetch_notes(&config.remote)
                .map_err(|error| FlowError::git("synchronize notes before publishing branch", error))?;
            !repo
                .note_anchor(&full_branch_name, &branch_config.parent)
                .map_err(|error| FlowError::git("resolve branch note anchor", error))?
                .is_empty()
        } else {
            false
        };

        println!("Pushing branch '{}' to '{}/{}'...", full_branch_name, config.remote, full_branch_name);
        repo.push_branch(&config.remote, &full_branch_name, &push_options).map_err(|error| {
            FlowError::git(format!("push branch '{}' to '{}'", full_branch_name, config.remote), error)
        })?;
        println!("Pushed branch '{}' to '{}/{}'.", full_branch_name, config.remote, full_branch_name);
        let _ = capture_branch(&repo, &branch_config.parent, &full_branch_name);
        let _ = authorship::capture_branch(&repo, &branch_config.parent, &full_branch_name);
        if has_note_anchor {
            println!("Synchronizing notes with '{}'...", config.remote);
            let pushed = repo.push_notes(&config.remote).map_err(|error| {
                FlowError::External(format!("branch published, but notes synchronization failed: {error}"))
            })?;
            if pushed.is_empty() {
                println!("  No local refs/notes/commits to push.");
            } else {
                for reference in pushed {
                    println!("  Pushed {reference}");
                }
            }
        }
        println!("Published '{}' to '{}/{}'.", full_branch_name, config.remote, full_branch_name);
        println!("Other team members can now track this branch with:");
        println!("    git flow {branch_type} track {short_name}");
        Ok(())
    })
}

fn resolve_push_options(directory: &path::Path, branch_type: &str, matches: &ArgMatches) -> Vec<String> {
    if matches.get_flag("no-push-option") {
        return Vec::new();
    }

    let key = format!("gitflow.{branch_type}.publish.push-option");
    let mut options = git::read_config_values(directory, &key, &ConfigScope::Default).unwrap_or_default();
    if let Some(cli_options) = matches.get_many::<String>("push-option") {
        options.extend(cli_options.cloned());
    }
    options
}
