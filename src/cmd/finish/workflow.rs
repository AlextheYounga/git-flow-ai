use crate::{
    cmd::{
        merge_preflight::{self, Strategy as MergeStrategy},
        merge_workflow,
        sync_preflight::{self, SyncPreflightRequest},
        worktree_cleanup::{self, WorktreeCleanupOptions},
    },
    config::{self, BranchConfig, Config},
    errors::FlowError,
    git::Repo,
    merge_state::{self, MergeState},
};

use super::{
    auto_update_children, can_resume_without_git_operation, complete_finish, load_operation_state,
    nonstandard, options::FinishOptions, resolve_branch_name_value,
};

pub(crate) struct FinishRequest<'a> {
    pub branch_type: &'a str,
    pub branch_name: &'a str,
    pub fetch: bool,
    pub push: bool,
}

pub(crate) fn run_with_request(request: FinishRequest<'_>) -> Result<(), FlowError> {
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
    let branch_type = request.branch_type;
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid topic type '{branch_type}'")))?;

    check_no_operation_in_progress(&repo)?;
    let (full_name, short_name) =
        resolve_branch_name_value(&repo, branch_config, Some(request.branch_name))?;
    validate_branch_target(&repo, branch_type, branch_config)?;
    let options = FinishOptions::for_ship(
        &config,
        branch_type,
        &short_name,
        &full_name,
        &directory,
        request.fetch,
        request.push,
    )?;
    perform_finish(
        &repo,
        &config,
        FinishTarget {
            branch_type,
            branch_config,
            full_name,
            short_name,
            options,
            force: false,
            keep_worktree: false,
            force_worktree: false,
        },
    )
}

pub(super) struct FinishTarget<'a> {
    pub branch_type: &'a str,
    pub branch_config: &'a BranchConfig,
    pub full_name: String,
    pub short_name: String,
    pub options: FinishOptions,
    pub force: bool,
    pub keep_worktree: bool,
    pub force_worktree: bool,
}

pub(super) fn check_no_operation_in_progress(repo: &Repo) -> Result<(), FlowError> {
    if let Some(state) = load_operation_state(repo)? {
        if state.action == "finish"
            && (can_resume_without_git_operation(&state) || repo.has_git_operation_in_progress())
        {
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
        merge_state::clear(repo)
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
    Ok(())
}

pub(super) fn validate_branch_target(
    repo: &Repo,
    branch_type: &str,
    branch_config: &BranchConfig,
) -> Result<(), FlowError> {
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
    Ok(())
}

pub(super) fn perform_finish(
    repo: &Repo,
    config: &Config,
    target: FinishTarget<'_>,
) -> Result<(), FlowError> {
    let FinishTarget {
        branch_type,
        branch_config,
        full_name,
        short_name,
        options,
        force,
        keep_worktree,
        force_worktree,
    } = target;
    if !full_name.starts_with(&branch_config.prefix) && !force {
        nonstandard::confirm(&full_name, branch_type, branch_config, &options)?;
    }
    sync_preflight::run(
        repo,
        SyncPreflightRequest {
            remote: &config.remote,
            branch_type,
            topic_branch: &full_name,
            short_name: &short_name,
            parent_branch: &branch_config.parent,
            operation: "finish",
            should_fetch: options.should_fetch,
            force,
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
        keep: keep_worktree,
        force: force_worktree,
    };
    if !options.keep_local {
        worktree_cleanup::preflight(repo, &full_name, worktree_options)?;
    }
    let (child_branches, child_strategies) = auto_update_children(config, &branch_config.parent);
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
    super::hooks::run_pre(repo, &state, &config.remote, branch_config.tag)?;
    if !state.keep_local {
        worktree_cleanup::preflight(
            repo,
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
    merge_preflight::check(
        repo,
        config,
        &state.full_branch_name,
        &state.parent_branch,
        MergeStrategy::from_name(&state.merge_strategy),
    )?;
    let (operation_repo, redirected) = worktree_cleanup::redirect_preferring_parent_worktree(
        repo,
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
    let state = merge_workflow::execute(&operation_repo, config, state, "delete_branch")?;
    complete_finish(&operation_repo, config, &state)
}
