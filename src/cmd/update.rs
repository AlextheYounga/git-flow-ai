use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    authorship,
    config::{BranchConfig, Config},
    coordination::messages,
    errors::FlowError,
    git::Repo,
    hooks::{self, HookAction, HookContext},
    prompts::{capture_branch, map_rebased},
    workflow::{
        preflight::{self, Strategy as MergeStrategy},
        state::{self, MergeState},
    },
    workspace::Workspace,
};

pub(in crate::cmd) fn command() -> Command {
    update_command("update", None, false)
}

pub(in crate::cmd) fn rebase_command() -> Command {
    update_command("rebase", None, true)
}

pub(in crate::cmd) fn topic_command(branch_type: &str) -> Command {
    update_command("update", Some(branch_type), false)
}

fn update_command(name: &str, branch_type: Option<&str>, force_rebase: bool) -> Command {
    let mut command = Command::new(name.to_owned())
        .about(if force_rebase {
            "Rebase the current branch onto its parent"
        } else {
            "Update a branch from its configured parent"
        })
        .arg(Arg::new("branch").index(1).value_name(if branch_type.is_some() { "NAME" } else { "BRANCH" }).help(
            if branch_type.is_some() {
                "Topic branch name (defaults to the current branch)"
            } else {
                "Configured topic or base branch (defaults to the current branch)"
            },
        ))
        .arg(
            Arg::new("continue")
                .short('c')
                .long("continue")
                .action(ArgAction::SetTrue)
                .help("Continue after resolving update conflicts"),
        )
        .arg(
            Arg::new("abort").short('a').long("abort").action(ArgAction::SetTrue).help("Abort the in-progress update"),
        );
    if !force_rebase {
        command = command.arg(
            Arg::new("rebase")
                .long("rebase")
                .action(ArgAction::SetTrue)
                .help("Use rebase instead of the configured update strategy"),
        );
    }
    command
}

pub(in crate::cmd) fn run(
    branch_type: Option<&str>,
    matches: &ArgMatches,
    force_rebase: bool,
) -> Result<(), FlowError> {
    let Workspace { repo, config, .. } = Workspace::open_initialized()?;

    let abort = matches.get_flag("abort");
    let should_continue = matches.get_flag("continue");
    if let Some(state) = state::load(&repo).map_err(|error| FlowError::git("load merge state", error))? {
        if repo.has_git_operation_in_progress() || (state.action == "update" && state.current_step == "preserve_note") {
            if state.action != "update" {
                return Err(FlowError::git(
                    "run update",
                    format!("a '{}' operation is already in progress for '{}'", state.action, state.full_branch_name),
                ));
            }
            if abort {
                if state.current_step == "preserve_note" {
                    return Err(FlowError::InvalidInput(
                        "the branch rewrite has completed; resolve the note conflict and use --continue".to_owned(),
                    ));
                }
                return abort_update(&repo);
            }
            if should_continue {
                return continue_update(&repo, state);
            }
            return Err(FlowError::UpdateInProgress(state.full_branch_name));
        }
        state::clear(&repo).map_err(|error| FlowError::git("clear stale merge state", error))?;
    } else if repo.has_git_operation_in_progress() {
        let branch = repo
            .current_branch()
            .map_err(|error| FlowError::git("get current branch", error))?
            .unwrap_or_else(|| "detached HEAD".to_owned());
        return Err(FlowError::git("run update", format!("a Git operation is already in progress for '{branch}'")));
    }

    if abort {
        return Ok(());
    }
    if should_continue {
        return Err(FlowError::NoMergeInProgress);
    }

    let target = resolve_target(&repo, &config, branch_type, matches)?;
    if !repo.branch_exists(&target.branch_name).map_err(|error| FlowError::git("check branch", error))? {
        return Err(FlowError::LocalBranchNotFound(target.branch_name));
    }
    let branch_config = config
        .branches
        .get(&target.config_name)
        .ok_or_else(|| FlowError::InvalidInput(format!("unknown branch type: {}", target.config_name)))?;
    if branch_config.parent.is_empty() {
        return Err(FlowError::InvalidInput(format!("no parent branch configured for '{}'", target.branch_name)));
    }
    if !repo.branch_exists(&branch_config.parent).map_err(|error| FlowError::git("check parent branch", error))? {
        return Err(FlowError::BranchNotFound(branch_config.parent.clone()));
    }

    let mut strategy = update_strategy(branch_config);
    let use_rebase = matches.try_get_one::<bool>("rebase").ok().flatten().copied().unwrap_or(false);
    if force_rebase || use_rebase {
        strategy = "rebase";
    }
    let hook_context = (branch_config.branch_type == "topic").then(|| {
        let short_name = branch_config.short_name(&target.branch_name);
        HookContext::for_topic_branch(
            &target.config_name,
            short_name,
            &target.branch_name,
            &branch_config.parent,
            &config.remote,
        )
    });

    let note_anchor = if strategy == "rebase" && branch_config.branch_type == "topic" {
        repo.note_anchor(&target.branch_name, &branch_config.parent)
            .map_err(|error| FlowError::git("resolve branch note anchor", error))?
    } else {
        String::new()
    };
    let prompt_commits = if strategy == "rebase" && branch_config.branch_type == "topic" {
        capture_branch(&repo, &branch_config.parent, &target.branch_name)
    } else {
        Vec::new()
    };
    let authorship_commits = if strategy == "rebase" && branch_config.branch_type == "topic" {
        authorship::capture_branch(&repo, &branch_config.parent, &target.branch_name)
    } else {
        Vec::new()
    };
    let message_commits = if strategy == "rebase" {
        messages::capture_branch(&repo, &branch_config.parent, &target.branch_name)
    } else {
        Vec::new()
    };
    let mut state = MergeState {
        action: "update".to_owned(),
        branch_type: target.config_name,
        branch_name: target.branch_name.clone(),
        current_step: "merge".to_owned(),
        parent_branch: branch_config.parent.clone(),
        merge_strategy: strategy.to_owned(),
        full_branch_name: target.branch_name.clone(),
        note_anchor,
        prompt_commits,
        authorship_commits,
        message_commits,
        ..MergeState::default()
    };
    let mut operation = || {
        preflight::check(
            &repo,
            &config,
            &target.branch_name,
            &branch_config.parent,
            MergeStrategy::from_name(strategy),
        )?;
        if repo.current_branch().map_err(|error| FlowError::git("get current branch", error))?.as_deref()
            != Some(&target.branch_name)
        {
            repo.checkout(&target.branch_name)
                .map_err(|error| FlowError::git(format!("checkout branch '{}'", target.branch_name), error))?;
        }

        match strategy {
            "rebase" => println!("Rebasing '{}' onto '{}'...", state.full_branch_name, state.parent_branch),
            "squash" => println!("Squashing '{}' into '{}'...", state.parent_branch, state.full_branch_name),
            _ => println!("Merging '{}' into '{}'...", state.parent_branch, state.full_branch_name),
        }
        let result = match strategy {
            "rebase" => repo.rebase_branch(&state.parent_branch),
            "squash" => repo.squash_merge_branch(&state.parent_branch),
            _ => repo.merge_branch(&state.parent_branch),
        };
        if let Err(error) = result {
            if repo.has_git_operation_in_progress()
                && repo
                    .has_unmerged_paths()
                    .map_err(|conflict_error| FlowError::git("inspect merge conflicts", conflict_error))?
            {
                state::save(&repo, &state).map_err(|state_error| FlowError::git("save merge state", state_error))?;
                return Err(FlowError::UnresolvedConflicts);
            }
            return Err(FlowError::git(
                format!("update branch '{}' from '{}'", state.full_branch_name, state.parent_branch),
                error,
            ));
        }

        if strategy == "rebase" {
            record_prompts_after_rebase(&repo, &state);
            record_authorship_after_rebase(&repo, &state);
            record_messages_after_rebase(&repo, &state)?;
        }
        if strategy == "rebase" && !state.note_anchor.is_empty() {
            preserve_rebased_note(&repo, &mut state)?;
        }

        print_updated_branch(&state);
        Ok(())
    };
    if let Some(hook_context) = hook_context {
        hooks::with_hooks(&repo, HookAction::Update, &hook_context, operation)
    } else {
        operation()
    }
}

struct Target {
    branch_name: String,
    config_name: String,
}

fn resolve_target(
    repo: &Repo,
    config: &Config,
    requested_type: Option<&str>,
    matches: &ArgMatches,
) -> Result<Target, FlowError> {
    let requested_name = matches.get_one::<String>("branch").map(String::as_str);
    if let Some(branch_type) = requested_type {
        let branch_config = config
            .topic_branch(branch_type)
            .ok_or_else(|| FlowError::InvalidInput(format!("unknown branch type: {branch_type}")))?;
        let branch_name = if let Some(name) = requested_name {
            branch_config.full_name(name)
        } else {
            let current = current_branch(repo)?;
            if !current.starts_with(&branch_config.prefix) {
                return Err(FlowError::InvalidInput(format!("current branch is not a {branch_type} branch")));
            }
            current
        };
        return Ok(Target { branch_name, config_name: branch_type.to_owned() });
    }

    let current = current_branch(repo)?;
    if let Some(branch_type) = super::topic::current_branch_type(&current, config)? {
        return Ok(Target { branch_name: current, config_name: branch_type });
    }

    let branch_name = requested_name.unwrap_or(&current).to_owned();
    if let Some((name, _branch)) =
        config.branches.iter().find(|(name, branch)| branch.branch_type == "base" && **name == branch_name)
    {
        return Ok(Target { branch_name, config_name: name.clone() });
    }
    if let Some(name) = super::topic::type_for_branch_name(&branch_name, config)? {
        return Ok(Target { branch_name, config_name: name });
    }
    Ok(Target { config_name: branch_name.clone(), branch_name })
}

fn current_branch(repo: &Repo) -> Result<String, FlowError> {
    repo.current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?
        .filter(|branch| !branch.is_empty())
        .ok_or_else(|| FlowError::git("get current branch", "no current branch"))
}

fn update_strategy(branch: &BranchConfig) -> &'static str {
    match branch.downstream_strategy.as_str() {
        "rebase" => "rebase",
        "squash" => "squash",
        _ => "merge",
    }
}

fn abort_update(repo: &Repo) -> Result<(), FlowError> {
    let abort = if repo.is_rebase_in_progress() {
        repo.abort_rebase()
    } else if repo.is_merge_in_progress() {
        repo.abort_merge()
    } else if repo.is_squash_merge_in_progress() {
        repo.abort_squash_merge()
    } else {
        Ok(())
    };
    abort.map_err(|error| FlowError::git("abort update", error))?;
    state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;
    Ok(())
}

fn continue_update(repo: &Repo, state: MergeState) -> Result<(), FlowError> {
    if state.current_step == "preserve_note" {
        repo.copy_note_anchor(&state.note_anchor, &state.note_destination)
            .map_err(|error| FlowError::git("preserve branch note", error))?;
        state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;
        print_updated_branch(&state);
        return Ok(());
    }
    if repo.has_unmerged_paths().map_err(|error| FlowError::git("inspect merge conflicts", error))? {
        return Err(FlowError::UnresolvedConflicts);
    }
    if state.merge_strategy == "squash" {
        return Err(FlowError::git(
            "continue squash-strategy update",
            "resuming a squash-strategy update is not supported; complete the commit manually or run 'git reset --merge' and re-run the update",
        ));
    }

    let result = if state.merge_strategy == "rebase" { repo.continue_rebase() } else { repo.commit_merge() };
    if let Err(error) = result {
        if repo.has_git_operation_in_progress()
            && repo
                .has_unmerged_paths()
                .map_err(|conflict_error| FlowError::git("inspect merge conflicts", conflict_error))?
        {
            return Err(FlowError::UnresolvedConflicts);
        }
        return Err(FlowError::git("continue update", error));
    }

    let mut state = state;
    if state.merge_strategy == "rebase" {
        record_prompts_after_rebase(repo, &state);
        record_authorship_after_rebase(repo, &state);
        record_messages_after_rebase(repo, &state)?;
    }
    if state.merge_strategy == "rebase" && !state.note_anchor.is_empty() {
        preserve_rebased_note(repo, &mut state)?;
    } else {
        state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;
    }

    print_updated_branch(&state);
    Ok(())
}

fn print_updated_branch(state: &MergeState) {
    println!("Updated '{}' from '{}' using {}.", state.full_branch_name, state.parent_branch, state.merge_strategy);
}

fn record_prompts_after_rebase(repo: &Repo, state: &MergeState) {
    if state.prompt_commits.is_empty() {
        return;
    }
    let _ = map_rebased(repo, &state.prompt_commits, &state.parent_branch, &state.full_branch_name);
}

fn record_authorship_after_rebase(repo: &Repo, state: &MergeState) {
    if state.authorship_commits.is_empty() {
        return;
    }
    let _ = authorship::map_rebased(repo, &state.authorship_commits, &state.parent_branch, &state.full_branch_name);
}

fn record_messages_after_rebase(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    if state.message_commits.is_empty() {
        return Ok(());
    }
    messages::map_rebased(repo, &state.message_commits, &state.parent_branch, &state.full_branch_name)
        .map_err(|error| FlowError::git("preserve branch messages", error))?;
    Ok(())
}

fn preserve_rebased_note(repo: &Repo, state: &mut MergeState) -> Result<(), FlowError> {
    state.note_destination = repo
        .rebased_note_anchor(&state.full_branch_name, &state.parent_branch, &state.note_anchor)
        .map_err(|error| FlowError::git("find rebased note anchor", error))?;
    if state.note_destination.is_empty() {
        return Err(FlowError::git(
            "preserve branch note",
            format!(
                "rebased branch {} no longer contains its note anchor {}",
                state.full_branch_name, state.note_anchor
            ),
        ));
    }
    state.current_step = "preserve_note".to_owned();
    state::save(repo, state).map_err(|error| FlowError::git("save merge state", error))?;
    repo.copy_note_anchor(&state.note_anchor, &state.note_destination)
        .map_err(|error| FlowError::git("preserve branch note", error))?;
    state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))
}
