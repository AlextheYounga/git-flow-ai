use crate::{
    config::Config,
    errors::FlowError,
    git::Repo,
    merge_state::{self, MergeState},
};

use super::message::expand_message;
use super::{
    commit_parent_merge, execute, mark_child_updated, merge_rebased_source, operation_name,
    record_prompts_after_rebase, record_prompts_after_squash, save_state,
};

pub(in crate::cmd) fn continue_operation(
    repo: &Repo,
    config: &Config,
    mut state: MergeState,
    terminal_step: &str,
) -> Result<MergeState, FlowError> {
    let operation = operation_name(&state);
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
                        FlowError::git(format!("continue {operation} rebase"), error)
                    }
                })?;
                record_prompts_after_rebase(repo, &state);
                if !state.note_anchor.is_empty() {
                    state.note_destination = repo
                        .rebased_note_anchor(
                            &state.full_branch_name,
                            &state.parent_branch,
                            &state.note_anchor,
                        )
                        .map_err(|error| FlowError::git("find rebased note anchor", error))?;
                    save_state(repo, &state)?;
                }
                repo.checkout(&state.parent_branch).map_err(|error| {
                    FlowError::git(
                        format!("checkout parent branch after {operation} rebase"),
                        error,
                    )
                })?;
                merge_rebased_source(repo, &state)?;
            } else if repo.is_merge_in_progress() {
                commit_parent_merge(repo, &state)?;
            } else if repo.is_squash_merge_in_progress() {
                let commit = if state.note_anchor.is_empty() {
                    repo.commit_with_message(&state.squash_message)
                } else {
                    repo.commit_allow_empty_with_message(&state.squash_message)
                };
                commit.map_err(|error| FlowError::git("commit squash integration", error))?;
                record_prompts_after_squash(repo, &state);
                if !state.note_anchor.is_empty() {
                    state.note_destination = repo
                        .commit_id("HEAD")
                        .map_err(|error| FlowError::git("find squash note destination", error))?;
                }
            } else {
                return Err(FlowError::NoMergeInProgress);
            }
            state.current_step = if state.note_destination.is_empty() {
                "create_tag"
            } else {
                "preserve_note"
            }
            .to_owned();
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
        "create_tag" => {}
        "preserve_note" => {}
        step if step == terminal_step => {}
        step => {
            return Err(FlowError::git(
                format!("continue {operation}"),
                format!("unknown {operation} step '{step}'"),
            ));
        }
    }
    execute(repo, config, state, terminal_step)
}

pub(in crate::cmd) fn abort(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    let operation = operation_name(state);
    if state.current_step == "preserve_note" {
        return Err(FlowError::InvalidInput(
            "the branch rewrite has completed; resolve the note conflict and use --continue"
                .to_owned(),
        ));
    }
    let abort_result = if repo.is_rebase_in_progress() {
        repo.abort_rebase()
    } else if repo.is_merge_in_progress() {
        repo.abort_merge()
    } else if repo.is_squash_merge_in_progress() {
        repo.abort_squash_merge()
    } else {
        Ok(())
    };
    abort_result.map_err(|error| FlowError::git(format!("abort {operation}"), error))?;
    let source_has_separate_worktree =
        crate::cmd::worktree_cleanup::topic_has_separate_worktree(repo, &state.full_branch_name)?;
    if !source_has_separate_worktree
        && repo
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
                FlowError::git(
                    format!("continue {} child rebase", operation_name(state)),
                    error,
                )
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

fn has_unresolved_conflicts(repo: &Repo) -> bool {
    repo.has_unmerged_paths().unwrap_or(false)
}
