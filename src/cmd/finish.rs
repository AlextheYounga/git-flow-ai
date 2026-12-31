mod cli;
mod hooks;
mod nonstandard;
mod options;
mod push;

use clap::{ArgMatches, Command};

use crate::{
    config::{self, BranchConfig, Config},
    errors::FlowError,
    git::{self, Repo},
    merge_state::{self, MergeState},
};

use self::options::FinishOptions;
use super::worktree_cleanup::{self, WorktreeCleanupOptions};

pub(super) fn command(branch_type: &str) -> Command {
    cli::command(branch_type)
}

pub(super) fn shorthand_command() -> Command {
    cli::shorthand_command()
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
    let mut repo =
        Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    if !config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        return Err(FlowError::NotInitialized);
    }
    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_type = match branch_type {
        Some(branch_type) => branch_type.to_owned(),
        None => super::topic::detect_current_branch_type(&repo, &config)?,
    };
    let branch_type = branch_type.as_str();
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid topic type '{branch_type}'")))?;

    let mut operation_state = load_operation_state(&repo)?;
    if operation_state.is_none()
        && (matches.get_flag("continue") || matches.get_flag("abort"))
        && let Ok((full_branch, _)) = resolve_branch_name(&repo, branch_config, matches)
        && let Some((state_repo, state)) = find_finish_state_across_worktrees(&repo, &full_branch)?
    {
        repo = state_repo;
        operation_state = Some(state);
    }
    if let Some(state) = operation_state {
        if state.action == "finish"
            && (can_resume_without_git_operation(&state) || repo.has_git_operation_in_progress())
        {
            if matches.get_flag("abort") {
                return super::merge_workflow::abort(&repo, &state);
            }
            if matches.get_flag("continue") {
                let name = state.full_branch_name.clone();
                let short_name = state.branch_name.clone();
                let options = FinishOptions::resolve(
                    &config,
                    &state.branch_type,
                    &short_name,
                    &name,
                    matches,
                    &directory,
                )?;
                let mut state = state;
                state.keep_local = options.keep_local;
                state.keep_remote = options.keep_remote;
                state.push_branches = options.push_branches;
                state.push_tag = options.push_tag;
                state.keep_worktree |= matches.get_flag("keep-worktree");
                state.force_worktree |= matches.get_flag("force-worktree");
                if !state.keep_local {
                    worktree_cleanup::preflight(
                        &repo,
                        &state.full_branch_name,
                        WorktreeCleanupOptions {
                            keep: state.keep_worktree,
                            force: state.force_worktree,
                        },
                    )?;
                }
                if state.current_step == "create_tag" {
                    state.should_tag = options.should_tag;
                    state.tag_name = options.tag_name;
                    state.tag_message = options.tag_message;
                    state.tag_message_file = options
                        .message_file
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    state.should_sign = options.should_sign;
                    state.signing_key = options.signing_key;
                }
                let state = super::merge_workflow::continue_operation(
                    &repo,
                    &config,
                    state,
                    "delete_branch",
                )?;
                return complete_finish(&repo, &config, &state);
            }
            return Err(FlowError::git(
                "run finish",
                format!(
                    "a finish operation is already in progress for '{}'; use 'git flow {} finish --continue' or '--abort'",
                    state.full_branch_name, state.branch_type
                ),
            ));
        }
        if repo.has_git_operation_in_progress() {
            return Err(FlowError::git(
                "run finish",
                format!(
                    "a '{}' operation is already in progress for '{}'",
                    state.action, state.full_branch_name
                ),
            ));
        }
        merge_state::clear(&repo)
            .map_err(|error| FlowError::git("clear stale merge state", error))?;
    } else if repo.has_git_operation_in_progress() {
        let branch = repo
            .current_branch()
            .map_err(|error| FlowError::git("get current branch", error))?
            .unwrap_or_else(|| "detached HEAD".to_owned());
        return Err(FlowError::git(
            "run finish",
            format!("a Git operation is already in progress for '{branch}'"),
        ));
    }

    if matches.get_flag("abort") {
        return Ok(());
    }
    if matches.get_flag("continue") {
        return Err(FlowError::NoMergeInProgress);
    }

    let (full_name, short_name) = resolve_branch_name(&repo, branch_config, matches)?;
    if branch_config.parent.is_empty() {
        return Err(FlowError::NoParentBranch(branch_type.to_owned()));
    }
    if branch_config.upstream_strategy.eq_ignore_ascii_case("none") {
        return Err(FlowError::NoUpstreamStrategy(branch_type.to_owned()));
    }
    if !repo
        .branch_exists(&branch_config.parent)
        .map_err(|error| FlowError::git("check parent branch", error))?
    {
        return Err(FlowError::BranchNotFound(branch_config.parent.clone()));
    }
    let options = FinishOptions::resolve(
        &config,
        branch_type,
        &short_name,
        &full_name,
        matches,
        &directory,
    )?;
    if !full_name.starts_with(&branch_config.prefix) && !matches.get_flag("force") {
        nonstandard::confirm(&full_name, branch_type, branch_config, &options)?;
    }
    super::sync_preflight::run(
        &repo,
        super::sync_preflight::SyncPreflightRequest {
            remote: &config.remote,
            branch_type,
            topic_branch: &full_name,
            short_name: &short_name,
            parent_branch: &branch_config.parent,
            operation: "finish",
            should_fetch: options.should_fetch,
            force: matches.get_flag("force"),
            tolerate_topic_ahead: true,
            fetch_failure_nonfatal: false,
            fast_forward_parent: false,
            check_parent_sync: true,
        },
    )?;
    if options.should_fetch
        && repo
            .remote_exists(&config.remote)
            .map_err(|error| FlowError::git("check configured remote", error))?
        && repo
            .has_note_anchor_candidate(&full_name, &branch_config.parent)
            .map_err(|error| FlowError::git("find branch note anchor", error))?
    {
        repo.fetch_notes(&config.remote)
            .map_err(|error| FlowError::git("synchronize branch notes", error))?;
    }
    let note_anchor = repo
        .note_anchor(&full_name, &branch_config.parent)
        .map_err(|error| FlowError::git("resolve branch note anchor", error))?;
    let prompt_commits = crate::prompts::capture_branch(&repo, &branch_config.parent, &full_name);
    if options.require_fast_forward
        && !repo
            .is_ancestor(
                &format!("refs/heads/{}", branch_config.parent),
                &format!("refs/heads/{full_name}"),
            )
            .map_err(|error| FlowError::git("check fast-forward precondition", error))?
    {
        return Err(FlowError::NotFastForwardable {
            parent: branch_config.parent.clone(),
            topic: full_name,
        });
    }
    if options.strategy == "rebase"
        && !options.require_fast_forward
        && let Some(entry) = repo
            .worktree_for_branch(&full_name)
            .map_err(|error| FlowError::git("look up worktree for branch", error))?
            .filter(|entry| !entry.main)
    {
        return Err(FlowError::RebaseWorktree {
            branch: full_name,
            path: entry.path.display().to_string(),
        });
    }
    let worktree_options = WorktreeCleanupOptions {
        keep: matches.get_flag("keep-worktree"),
        force: matches.get_flag("force-worktree"),
    };
    if !options.keep_local {
        worktree_cleanup::preflight(&repo, &full_name, worktree_options)?;
    }
    let (child_branches, child_strategies) = auto_update_children(&config, &branch_config.parent);
    for child in &child_branches {
        println!("Found child base branch '{child}' with auto-update enabled");
    }

    let state = MergeState {
        action: "finish".to_owned(),
        branch_type: branch_type.to_owned(),
        branch_name: short_name,
        current_step: "merge".to_owned(),
        parent_branch: branch_config.parent.clone(),
        merge_strategy: options.strategy.clone(),
        full_branch_name: full_name,
        note_anchor,
        prompt_commits,
        no_fast_forward: options.no_fast_forward,
        require_fast_forward: options.require_fast_forward,
        preserve_merges: options.preserve_merges,
        child_branches,
        child_strategies,
        squash_message: options.squash_message,
        merge_message: options.merge_message,
        update_message: options.update_message,
        should_tag: options.should_tag,
        tag_name: options.tag_name,
        tag_message: options.tag_message,
        tag_message_file: options
            .message_file
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        should_sign: options.should_sign,
        signing_key: options.signing_key,
        keep_local: options.keep_local,
        keep_remote: options.keep_remote,
        keep_worktree: worktree_options.keep,
        force_worktree: worktree_options.force,
        push_branches: options.push_branches,
        push_tag: options.push_tag,
        ..MergeState::default()
    };
    hooks::run_pre(&repo, &state, &config.remote, branch_config.tag)?;
    if !state.keep_local {
        worktree_cleanup::preflight(
            &repo,
            &state.full_branch_name,
            WorktreeCleanupOptions {
                keep: state.keep_worktree,
                force: state.force_worktree,
            },
        )?;
    }
    for child in &state.child_branches {
        if let Some(entry) = repo
            .worktree_for_branch(child)
            .map_err(|error| FlowError::git("look up child worktree", error))?
            .filter(|entry| !entry.main)
        {
            return Err(FlowError::ChildBranchWorktree {
                branch: child.clone(),
                path: entry.path.display().to_string(),
            });
        }
    }
    let (operation_repo, redirected) = worktree_cleanup::redirect_preferring_parent_worktree(
        &repo,
        &state.full_branch_name,
        &state.parent_branch,
    )?;
    let redirected_state = if redirected {
        merge_state::load(&operation_repo)
            .map_err(|error| FlowError::git("inspect operation worktree state", error))?
    } else {
        None
    };
    if redirected && (redirected_state.is_some() || operation_repo.has_git_operation_in_progress())
    {
        let operation = redirected_state.map_or_else(
            || "another Git operation is in progress".to_owned(),
            |state| {
                format!(
                    "{} for branch '{}' is in progress",
                    state.action, state.full_branch_name
                )
            },
        );
        return Err(FlowError::git(
            "run finish",
            format!(
                "cannot redirect finish into busy worktree {}: {operation}",
                operation_repo.work_tree().display(),
            ),
        ));
    }
    merge_state::save(&operation_repo, &state)
        .map_err(|error| FlowError::git("save merge state", error))?;
    let state = super::merge_workflow::execute(&operation_repo, &config, state, "delete_branch")?;
    complete_finish(&operation_repo, &config, &state)
}

fn load_operation_state(repo: &Repo) -> Result<Option<MergeState>, FlowError> {
    let operation_in_progress = repo.has_git_operation_in_progress();
    match merge_state::load(repo) {
        Ok(state) => Ok(state),
        Err(error) if operation_in_progress => {
            Err(FlowError::git("load in-progress merge state", error))
        }
        Err(error) => {
            merge_state::clear(repo)
                .map_err(|clear_error| FlowError::git("clear stale merge state", clear_error))?;
            eprintln!("Note: cleared stale merge state from a previous operation: {error}");
            Ok(None)
        }
    }
}

fn can_resume_without_git_operation(state: &MergeState) -> bool {
    super::merge_workflow::can_resume_without_git_operation(state, "delete_branch")
}

fn resolve_branch_name(
    repo: &Repo,
    branch_config: &BranchConfig,
    matches: &ArgMatches,
) -> Result<(String, String), FlowError> {
    let requested = if let Some(name) = matches.try_get_one::<String>("name").ok().flatten() {
        name.clone()
    } else {
        let current = repo
            .current_branch()
            .map_err(|error| FlowError::git("get current branch", error))?
            .filter(|branch| !branch.is_empty() && branch != "HEAD")
            .ok_or_else(|| FlowError::git("get current branch", "no current branch"))?;
        if !current.starts_with(&branch_config.prefix) {
            return Err(FlowError::InvalidInput(format!(
                "current branch '{current}' is not a {} branch",
                branch_config.branch_type
            )));
        }
        current
    };

    let full_name = if repo
        .branch_exists(&requested)
        .map_err(|error| FlowError::git("check branch", error))?
    {
        requested
    } else if !requested.starts_with(&branch_config.prefix)
        && repo
            .branch_exists(&format!("{}{requested}", branch_config.prefix))
            .map_err(|error| FlowError::git("check branch", error))?
    {
        format!("{}{requested}", branch_config.prefix)
    } else {
        return Err(FlowError::LocalBranchNotFound(requested));
    };
    let short_name = full_name
        .strip_prefix(&branch_config.prefix)
        .unwrap_or_else(|| full_name.rsplit('/').next().unwrap_or(&full_name))
        .to_owned();
    Ok((full_name, short_name))
}

fn auto_update_children(
    config: &Config,
    parent: &str,
) -> (Vec<String>, std::collections::BTreeMap<String, String>) {
    let mut children = Vec::new();
    let mut strategies = std::collections::BTreeMap::new();
    for (name, branch) in &config.branches {
        if branch.branch_type == "base" && branch.parent == parent && branch.auto_update {
            children.push(name.clone());
            strategies.insert(name.clone(), branch.downstream_strategy.clone());
        }
    }
    (children, strategies)
}

fn complete_finish(repo: &Repo, config: &Config, state: &MergeState) -> Result<(), FlowError> {
    merge_state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;

    if !state.keep_remote
        && repo
            .remote_exists(&config.remote)
            .map_err(|error| FlowError::git("check configured remote", error))?
        && repo
            .remote_branch_exists(&config.remote, &state.full_branch_name)
            .map_err(|error| FlowError::git("check remote branch", error))?
    {
        repo.delete_remote_branch(&config.remote, &state.full_branch_name)
            .map_err(|error| {
                FlowError::git(
                    format!(
                        "delete remote branch '{}/{}'",
                        config.remote, state.full_branch_name
                    ),
                    error,
                )
            })?;
    }

    let landing_branch = state
        .child_branches
        .last()
        .map(String::as_str)
        .unwrap_or(&state.parent_branch);
    if repo
        .current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?
        .as_deref()
        != Some(landing_branch)
    {
        repo.checkout(landing_branch).map_err(|error| {
            FlowError::git(format!("checkout branch '{landing_branch}'"), error)
        })?;
    }

    if !state.keep_local {
        let preferred = worktree_cleanup::parent_worktree_path(repo, landing_branch)?;
        let operation_repo = worktree_cleanup::free(
            repo,
            &state.full_branch_name,
            WorktreeCleanupOptions {
                keep: state.keep_worktree,
                force: state.force_worktree,
            },
            preferred.as_deref(),
        )?;
        operation_repo
            .delete_branch(&state.full_branch_name, true)
            .map_err(|error| {
                FlowError::git(format!("delete branch '{}'", state.full_branch_name), error)
            })?;
        let key = git::base_branch_key(&state.full_branch_name);
        if let Err(error) = git::unset_config_if_present(operation_repo.work_tree(), &key) {
            eprintln!("Warning: Failed to clean up base config: {error}");
        }
    }

    push::push_finished_refs(repo, config, state)?;

    println!(
        "Successfully finished branch '{}' and updated {} child base branches",
        state.full_branch_name,
        state.updated_branches.len()
    );
    println!("You are now on branch '{landing_branch}'");
    hooks::run_post(repo, state, &config.remote);
    Ok(())
}

fn find_finish_state_across_worktrees(
    repo: &Repo,
    branch: &str,
) -> Result<Option<(Repo, MergeState)>, FlowError> {
    for entry in repo
        .list_worktrees()
        .map_err(|error| FlowError::git("list worktrees", error))?
    {
        if git::same_path(&entry.path, repo.work_tree()) {
            continue;
        }
        let Ok(candidate) = Repo::open(&entry.path) else {
            continue;
        };
        let state = merge_state::load(&candidate)
            .map_err(|error| FlowError::git("load merge state", error))?;
        if let Some(state) = state
            && state.action == "finish"
            && state.full_branch_name == branch
        {
            return Ok(Some((candidate, state)));
        }
    }
    Ok(None)
}
