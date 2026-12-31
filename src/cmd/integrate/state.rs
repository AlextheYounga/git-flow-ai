use crate::{
    config::Config,
    errors::FlowError,
    git::Repo,
    merge_state::{self, MergeState},
};

pub(super) fn can_resume_without_git_operation(state: &MergeState) -> bool {
    matches!(state.current_step.as_str(), "create_tag" | "integrate_done")
}

pub(super) fn execute(
    repo: &Repo,
    config: &Config,
    mut state: MergeState,
) -> Result<(), FlowError> {
    loop {
        match state.current_step.as_str() {
            "merge" => {
                run_parent_integration(repo, &state)?;
                state.current_step = "create_tag".to_owned();
                save_state(repo, &state)?;
            }
            "create_tag" => {
                create_tag(repo, &state)?;
                state.current_step = "update_children".to_owned();
                save_state(repo, &state)?;
            }
            "update_children" => {
                let Some(child) = next_child(&state) else {
                    state.current_step = "integrate_done".to_owned();
                    save_state(repo, &state)?;
                    continue;
                };
                update_child(repo, config, &mut state, &child)?;
            }
            "integrate_done" => {
                repo.checkout(&state.parent_branch).map_err(|error| {
                    FlowError::git(
                        format!("checkout parent branch '{}'", state.parent_branch),
                        error,
                    )
                })?;
                merge_state::clear(repo)
                    .map_err(|error| FlowError::git("clear merge state", error))?;
                println!(
                    "Successfully integrated '{}' into '{}' and updated {} child base branch(es)",
                    state.full_branch_name,
                    state.parent_branch,
                    state.updated_branches.len()
                );
                return Ok(());
            }
            step => {
                return Err(FlowError::git(
                    "resume integrate",
                    format!("unknown integrate step '{step}'"),
                ));
            }
        }
    }
}

pub(super) fn continue_operation(
    repo: &Repo,
    config: &Config,
    mut state: MergeState,
) -> Result<(), FlowError> {
    if repo
        .has_unmerged_paths()
        .map_err(|error| FlowError::git("inspect merge conflicts", error))?
    {
        return Err(FlowError::UnresolvedConflicts);
    }
    match state.current_step.as_str() {
        "merge" => {
            if repo.is_rebase_in_progress() {
                repo.continue_rebase().map_err(|error| {
                    if has_unresolved_conflicts(repo) {
                        FlowError::UnresolvedConflicts
                    } else {
                        FlowError::git("continue integrate rebase", error)
                    }
                })?;
                repo.checkout(&state.parent_branch).map_err(|error| {
                    FlowError::git("checkout parent branch after rebase", error)
                })?;
                merge_rebased_source(repo, &state)?;
            } else if repo.is_merge_in_progress() {
                commit_parent_merge(repo, &state)?;
            } else if repo.is_squash_merge_in_progress() {
                repo.commit_with_message(&state.squash_message)
                    .map_err(|error| FlowError::git("commit squash integration", error))?;
            } else {
                return Err(FlowError::NoMergeInProgress);
            }
            state.current_step = "create_tag".to_owned();
            save_state(repo, &state)?;
        }
        "update_children" => {
            if repo.has_git_operation_in_progress() {
                let child = if state.current_child_branch.is_empty() {
                    repo.current_branch()
                        .map_err(|error| FlowError::git("get current child branch", error))?
                        .unwrap_or_default()
                } else {
                    state.current_child_branch.clone()
                };
                if child.is_empty() {
                    return Err(FlowError::git(
                        "continue child update",
                        "could not determine the child branch",
                    ));
                }
                continue_child_update(repo, &state, &child)?;
                mark_child_updated(&mut state, &child);
                save_state(repo, &state)?;
            }
        }
        "create_tag" | "integrate_done" => {}
        step => {
            return Err(FlowError::git(
                "continue integrate",
                format!("unknown integrate step '{step}'"),
            ));
        }
    }
    execute(repo, config, state)
}

pub(super) fn abort(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    let abort_result = if repo.is_rebase_in_progress() {
        repo.abort_rebase()
    } else if repo.is_merge_in_progress() {
        repo.abort_merge()
    } else if repo.is_squash_merge_in_progress() {
        repo.abort_squash_merge()
    } else {
        Ok(())
    };
    abort_result.map_err(|error| FlowError::git("abort integrate", error))?;
    if repo
        .branch_exists(&state.full_branch_name)
        .map_err(|error| FlowError::git("check source branch", error))?
    {
        repo.checkout(&state.full_branch_name).map_err(|error| {
            FlowError::git(
                format!("checkout source branch '{}'", state.full_branch_name),
                error,
            )
        })?;
    }
    merge_state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;
    Ok(())
}

fn run_parent_integration(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    if state.merge_strategy == "rebase" {
        repo.checkout(&state.full_branch_name)
            .map_err(|error| FlowError::git("checkout source branch for rebase", error))?;
        if let Err(error) = repo.rebase_with_options(&state.parent_branch, state.preserve_merges) {
            return conflict_or_git_error(repo, "rebase source branch", error);
        }
        repo.checkout(&state.parent_branch)
            .map_err(|error| FlowError::git("checkout parent branch after rebase", error))?;
        merge_rebased_source(repo, state)?;
    } else {
        repo.checkout(&state.parent_branch)
            .map_err(|error| FlowError::git("checkout parent branch", error))?;
        let result = if state.merge_strategy == "squash" {
            repo.squash_merge_with_message(&state.full_branch_name, &state.squash_message)
        } else {
            repo.merge_ref(
                &state.full_branch_name,
                state.no_fast_forward,
                nonempty_message(&state.merge_message)
                    .map(|message| {
                        expand_message(message, &state.full_branch_name, &state.parent_branch)
                    })
                    .as_deref(),
            )
        };
        if let Err(error) = result {
            return conflict_or_git_error(repo, "integrate source branch", error);
        }
    }
    Ok(())
}

fn merge_rebased_source(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    let message = nonempty_message(&state.merge_message)
        .map(|message| expand_message(message, &state.full_branch_name, &state.parent_branch));
    if let Err(error) = repo.merge_ref(
        &state.full_branch_name,
        state.no_fast_forward,
        message.as_deref(),
    ) {
        return conflict_or_git_error(repo, "merge rebased source branch", error);
    }
    Ok(())
}

fn commit_parent_merge(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    let message = nonempty_message(&state.merge_message)
        .map(|message| expand_message(message, &state.full_branch_name, &state.parent_branch))
        .unwrap_or_else(|| {
            format!(
                "Merge branch '{}' into {}",
                state.full_branch_name, state.parent_branch
            )
        });
    repo.commit_with_message(&message)
        .map_err(|error| FlowError::git("commit integrate merge", error))
}

fn create_tag(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    if !state.should_tag {
        return Ok(());
    }
    let message_file =
        (!state.tag_message_file.is_empty()).then(|| std::path::Path::new(&state.tag_message_file));
    repo.create_annotated_tag(
        &state.tag_name,
        &state.tag_message,
        message_file,
        state.should_sign,
        &state.signing_key,
    )
    .map_err(|error| FlowError::git(format!("create tag '{}'", state.tag_name), error))
}

fn update_child(
    repo: &Repo,
    config: &Config,
    state: &mut MergeState,
    child: &str,
) -> Result<(), FlowError> {
    println!(
        "Updating child base branch '{child}' from '{}'...",
        state.parent_branch
    );
    state.current_child_branch = child.to_owned();
    save_state(repo, state)?;
    let strategy = state
        .child_strategies
        .get(child)
        .filter(|strategy| !strategy.is_empty())
        .cloned()
        .or_else(|| {
            config
                .branches
                .get(child)
                .map(|branch| branch.downstream_strategy.clone())
        })
        .unwrap_or_else(|| "merge".to_owned());
    let strategy_name = strategy.to_ascii_lowercase();
    repo.checkout(child)
        .map_err(|error| FlowError::git(format!("checkout child branch '{child}'"), error))?;
    let result = match strategy_name.as_str() {
        "rebase" => repo.rebase_branch(&state.parent_branch),
        "squash" => {
            let message = if state.update_message.is_empty() {
                format!("Squashed commit of branch '{}'", state.parent_branch)
            } else {
                expand_message(&state.update_message, child, &state.parent_branch)
            };
            repo.squash_merge_with_message(&state.parent_branch, &message)
        }
        _ => {
            let message = nonempty_message(&state.update_message)
                .map(|message| expand_message(message, child, &state.parent_branch));
            repo.merge_ref(&state.parent_branch, message.is_some(), message.as_deref())
        }
    };
    if let Err(error) = result {
        return conflict_or_git_error(repo, "update child base branch", error);
    }
    mark_child_updated(state, child);
    save_state(repo, state)
}

fn continue_child_update(repo: &Repo, state: &MergeState, child: &str) -> Result<(), FlowError> {
    let strategy = state
        .child_strategies
        .get(child)
        .map(String::as_str)
        .unwrap_or("merge");
    match strategy.to_ascii_lowercase().as_str() {
        "rebase" => repo.continue_rebase().map_err(|error| {
            if has_unresolved_conflicts(repo) {
                FlowError::UnresolvedConflicts
            } else {
                FlowError::git("continue child rebase", error)
            }
        }),
        "squash" => {
            let message = if state.update_message.is_empty() {
                format!(
                    "Update {child}: squashed changes from {}",
                    state.parent_branch
                )
            } else {
                expand_message(&state.update_message, child, &state.parent_branch)
            };
            repo.commit_with_message(&message)
                .map_err(|error| FlowError::git("commit squashed child update", error))
        }
        _ => {
            let message = if state.update_message.is_empty() {
                format!("Merge branch '{}' into {child}", state.parent_branch)
            } else {
                expand_message(&state.update_message, child, &state.parent_branch)
            };
            repo.commit_with_message(&message)
                .map_err(|error| FlowError::git("commit child update", error))
        }
    }
}

fn next_child(state: &MergeState) -> Option<String> {
    state
        .child_branches
        .iter()
        .find(|child| !state.updated_branches.contains(child))
        .cloned()
}

fn mark_child_updated(state: &mut MergeState, child: &str) {
    if !state
        .updated_branches
        .iter()
        .any(|updated| updated == child)
    {
        state.updated_branches.push(child.to_owned());
    }
    state.current_child_branch.clear();
}

fn save_state(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    merge_state::save(repo, state).map_err(|error| FlowError::git("save merge state", error))
}

fn conflict_or_git_error(repo: &Repo, operation: &str, error: String) -> Result<(), FlowError> {
    if repo.has_git_operation_in_progress()
        && repo
            .has_unmerged_paths()
            .map_err(|conflict_error| FlowError::git("inspect merge conflicts", conflict_error))?
    {
        Err(FlowError::UnresolvedConflicts)
    } else {
        Err(FlowError::git(operation, error))
    }
}

fn has_unresolved_conflicts(repo: &Repo) -> bool {
    repo.has_unmerged_paths().unwrap_or(false)
}

fn nonempty_message(message: &str) -> Option<&str> {
    (!message.is_empty()).then_some(message)
}

fn expand_message(message: &str, branch: &str, parent: &str) -> String {
    let mut expanded = String::with_capacity(message.len());
    let mut characters = message.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            expanded.push(character);
            continue;
        }
        match characters.next() {
            Some('b') => expanded.push_str(branch),
            Some('B') => expanded.push_str(&format!("refs/heads/{branch}")),
            Some('p') => expanded.push_str(parent),
            Some('P') => expanded.push_str(&format!("refs/heads/{parent}")),
            Some('%') => expanded.push('%'),
            Some(other) => {
                expanded.push('%');
                expanded.push(other);
            }
            None => expanded.push('%'),
        }
    }
    expanded
}
