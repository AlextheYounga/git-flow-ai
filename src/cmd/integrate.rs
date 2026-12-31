mod options;
mod state;

use clap::{ArgMatches, Command};

use crate::{
    cmd::merge_preflight::{self, Strategy as MergeStrategy},
    config::{self, BranchConfig, Config},
    errors::FlowError,
    git::Repo,
    merge_state::{self, MergeState},
};

use self::options::IntegrateOptions;

pub(super) fn command() -> Command {
    options::command()
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let invocation_directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&invocation_directory)
        .map_err(|error| FlowError::git("open repository", error))?;
    if !config::is_initialized(&invocation_directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        return Err(FlowError::NotInitialized);
    }
    let config = config::load_config(&invocation_directory)
        .map_err(|error| FlowError::git("load configuration", error))?;

    let git_operation_in_progress = repo.has_git_operation_in_progress();
    let abort = matches.get_flag("abort");
    let should_continue = matches.get_flag("continue");
    let saved_state = match merge_state::load(&repo) {
        Ok(state) => state,
        Err(error) if git_operation_in_progress => {
            return Err(FlowError::git("load in-progress merge state", error));
        }
        Err(error) => {
            merge_state::clear(&repo)
                .map_err(|error| FlowError::git("clear stale merge state", error))?;
            eprintln!("Note: cleared stale merge state from a previous operation: {error}");
            None
        }
    };
    if let Some(state) = saved_state {
        if git_operation_in_progress
            && (state.action.is_empty()
                || state.branch_type.is_empty()
                || state.full_branch_name.is_empty()
                || state.current_step.is_empty())
        {
            return Err(FlowError::git(
                "run integrate",
                "a Git operation is in progress but its owner state is incomplete",
            ));
        }
        if state.action == "integrate" {
            if state::can_resume_without_git_operation(&state) || git_operation_in_progress {
                if abort {
                    return state::abort(&repo, &state);
                }
                if should_continue {
                    return state::continue_operation(&repo, &config, state);
                }
                return Err(FlowError::git(
                    "run integrate",
                    format!(
                        "an integrate operation is already in progress for '{}'; use 'git flow integrate --continue' or '--abort'",
                        state.full_branch_name
                    ),
                ));
            }
            merge_state::clear(&repo)
                .map_err(|error| FlowError::git("clear stale merge state", error))?;
        } else if git_operation_in_progress {
            return Err(FlowError::git(
                "run integrate",
                format!(
                    "a '{}' operation is already in progress for '{}'",
                    state.action, state.full_branch_name
                ),
            ));
        } else {
            merge_state::clear(&repo)
                .map_err(|error| FlowError::git("clear stale merge state", error))?;
        }
    } else if git_operation_in_progress {
        let branch = repo
            .current_branch()
            .map_err(|error| FlowError::git("get current branch", error))?
            .unwrap_or_else(|| "detached HEAD".to_owned());
        return Err(FlowError::git(
            "run integrate",
            format!("a Git operation is already in progress for '{branch}'"),
        ));
    }

    if abort {
        return Ok(());
    }
    if should_continue {
        return Err(FlowError::NoMergeInProgress);
    }

    let requested = match matches.get_one::<String>("branch") {
        Some(branch) => branch.clone(),
        None => current_branch(&repo)?,
    };
    let branch_name = resolve_base_branch_name(&repo, &config, &requested)?;
    let branch_config = config.branches.get(&branch_name).ok_or_else(|| {
        FlowError::InvalidInput(format!("unknown configured branch '{branch_name}'"))
    })?;
    validate_base_branch(&repo, &branch_name, branch_config)?;

    let options = IntegrateOptions::resolve(&config, &branch_name, matches, &invocation_directory);
    if options.should_tag && options.tag_name.is_empty() {
        return Err(FlowError::TagEnabledNoName);
    }

    fetch_before_integrate(&repo, &config, &branch_name, branch_config, &options);
    merge_preflight::check(
        &repo,
        &config,
        &branch_name,
        &branch_config.parent,
        MergeStrategy::from_name(&options.strategy),
    )?;

    let (child_branches, child_strategies) = auto_update_children(&config, &branch_config.parent);
    for child in &child_branches {
        println!("Found child base branch '{child}' with auto-update enabled");
    }
    let state = MergeState {
        action: "integrate".to_owned(),
        branch_type: branch_name.clone(),
        branch_name: branch_name.clone(),
        current_step: "merge".to_owned(),
        parent_branch: branch_config.parent.clone(),
        merge_strategy: options.strategy.clone(),
        full_branch_name: branch_name,
        no_fast_forward: options.no_fast_forward,
        require_fast_forward: false,
        preserve_merges: options.preserve_merges,
        child_branches,
        child_strategies,
        squash_message: options.squash_message.clone(),
        merge_message: options.merge_message.clone(),
        update_message: options.update_message.clone(),
        should_tag: options.should_tag,
        tag_name: options.tag_name.clone(),
        tag_message: options.tag_message.clone(),
        tag_message_file: options
            .message_file
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        should_sign: options.should_sign,
        signing_key: options.signing_key.clone(),
        ..MergeState::default()
    };

    merge_state::save(&repo, &state).map_err(|error| FlowError::git("save merge state", error))?;
    state::execute(&repo, &config, state)
}

fn current_branch(repo: &Repo) -> Result<String, FlowError> {
    repo.current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?
        .filter(|branch| !branch.is_empty() && branch != "HEAD")
        .ok_or_else(|| FlowError::git("get current branch", "no current branch"))
}

fn resolve_base_branch_name(
    repo: &Repo,
    config: &Config,
    requested: &str,
) -> Result<String, FlowError> {
    if let Some(canonical) = config.resolve_branch_name(requested) {
        return Ok(canonical.to_owned());
    }
    if repo
        .branch_exists(requested)
        .map_err(|error| FlowError::git("check branch", error))?
    {
        return Err(FlowError::NotBaseBranch(requested.to_owned()));
    }
    Err(FlowError::BranchNotFound(requested.to_owned()))
}

fn validate_base_branch(
    repo: &Repo,
    branch_name: &str,
    branch: &BranchConfig,
) -> Result<(), FlowError> {
    if branch.branch_type != "base" {
        return Err(FlowError::NotBaseBranch(branch_name.to_owned()));
    }
    if branch.parent.is_empty() {
        return Err(FlowError::NoParentBranch(branch_name.to_owned()));
    }
    if branch.parent == branch_name {
        return Err(FlowError::SelfParent(branch_name.to_owned()));
    }
    if branch.upstream_strategy.eq_ignore_ascii_case("none") {
        return Err(FlowError::NoUpstreamStrategy(branch_name.to_owned()));
    }
    if !repo
        .branch_exists(branch_name)
        .map_err(|error| FlowError::git("check source branch", error))?
    {
        return Err(FlowError::BranchNotFound(branch_name.to_owned()));
    }
    if !repo
        .branch_exists(&branch.parent)
        .map_err(|error| FlowError::git("check parent branch", error))?
    {
        return Err(FlowError::BranchNotFound(branch.parent.clone()));
    }
    Ok(())
}

fn fetch_before_integrate(
    repo: &Repo,
    config: &Config,
    source: &str,
    branch: &BranchConfig,
    options: &IntegrateOptions,
) {
    if !options.should_fetch || !repo.remote_exists(&config.remote).unwrap_or(false) {
        return;
    }

    println!("Fetching from remote '{}'...", config.remote);
    let parent_refspec = format!("{}:{}", branch.parent, branch.parent);
    let parent_fetched = match repo.fetch_refspec(&config.remote, &parent_refspec) {
        Ok(()) => true,
        Err(error) => {
            println!(
                "Warning: could not fetch parent branch '{}': {error}",
                branch.parent
            );
            println!(
                "Warning: integrating against the local '{}', which may be behind the remote",
                branch.parent
            );
            false
        }
    };
    if let Err(error) = repo.fetch_refspec(&config.remote, source) {
        println!("Note: could not fetch branch '{source}': {error}");
    }
    if parent_fetched {
        println!("Fetch completed");
    }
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
