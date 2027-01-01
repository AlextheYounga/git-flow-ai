use std::path;
mod message;
pub(crate) mod preflight;
mod recovery;
pub(crate) mod state;
pub(crate) mod sync_preflight;

use crate::{
    authorship::{self, AuthorshipMode},
    config::Config,
    coordination::messages,
    errors::FlowError,
    git::Repo,
    hooks::{self, FilterContext},
    prompts::{consolidate_onto, map_rebased},
};

use self::{
    message::{expand_message, nonempty_message},
    preflight::Strategy as MergeStrategy,
    state::MergeState,
};
pub(crate) use recovery::{abort, continue_operation};

pub(crate) fn can_resume_without_git_operation(state: &MergeState, terminal_step: &str) -> bool {
    state.current_step == "preserve_note" || state.current_step == "create_tag" || state.current_step == terminal_step
}

pub(crate) fn execute(
    repo: &Repo,
    config: &Config,
    mut state: MergeState,
    terminal_step: &str,
) -> Result<MergeState, FlowError> {
    let operation = operation_name(&state);
    loop {
        match state.current_step.as_str() {
            "merge" => {
                run_parent_integration(repo, &mut state)?;
                state.current_step =
                    if state.note_destination.is_empty() { "create_tag" } else { "preserve_note" }.to_owned();
                save_state(repo, &state)?;
            }
            "preserve_note" => {
                let copy_result = if state.merge_strategy == "rebase" {
                    repo.copy_note_anchor(&state.note_anchor, &state.note_destination)
                } else {
                    repo.copy_note(&state.note_anchor, &state.note_destination)
                };
                copy_result.map_err(|error| FlowError::git("preserve branch note", error))?;
                state.current_step = "create_tag".to_owned();
                save_state(repo, &state)?;
            }
            "create_tag" => {
                create_tag(repo, config, &state)?;
                state.current_step = "update_children".to_owned();
                save_state(repo, &state)?;
            }
            "update_children" => {
                let Some(child) = next_child(&state) else {
                    state.current_step = terminal_step.to_owned();
                    save_state(repo, &state)?;
                    continue;
                };
                update_child(repo, config, &mut state, &child)?;
            }
            step if step == terminal_step => return Ok(state),
            step => {
                return Err(FlowError::git(
                    format!("resume {operation}"),
                    format!("unknown {operation} step '{step}'"),
                ));
            }
        }
    }
}

fn operation_name(state: &MergeState) -> &'static str {
    if state.action == "finish" { "finish" } else { "integrate" }
}

fn run_parent_integration(repo: &Repo, state: &mut MergeState) -> Result<(), FlowError> {
    let operation = operation_name(state);
    match state.merge_strategy.as_str() {
        "rebase" => println!("Rebasing '{}' onto '{}'...", state.full_branch_name, state.parent_branch),
        "squash" => println!("Squashing '{}' into '{}'...", state.full_branch_name, state.parent_branch),
        _ => println!("Merging '{}' into '{}'...", state.full_branch_name, state.parent_branch),
    }
    if state.merge_strategy == "rebase" && !state.require_fast_forward {
        repo.checkout(&state.full_branch_name)
            .map_err(|error| FlowError::git("checkout source branch for rebase", error))?;
        if let Err(error) = repo.rebase_with_options(&state.parent_branch, state.preserve_merges) {
            return conflict_or_git_error(repo, &format!("rebase source branch during {operation}"), error);
        }
        record_prompts_after_rebase(repo, state);
        record_authorship_after_rebase(repo, state);
        record_messages_after_rebase(repo, state)?;
        if !state.note_anchor.is_empty() {
            state.note_destination = repo
                .rebased_note_anchor(&state.full_branch_name, &state.parent_branch, &state.note_anchor)
                .map_err(|error| FlowError::git("find rebased note anchor", error))?;
            save_state(repo, state)?;
        }
        repo.checkout(&state.parent_branch)
            .map_err(|error| FlowError::git("checkout parent branch after rebase", error))?;
        merge_rebased_source(repo, state)?;
    } else {
        repo.checkout(&state.parent_branch).map_err(|error| FlowError::git("checkout parent branch", error))?;
        let result = if state.merge_strategy == "squash" {
            let (message, skip_authorship_hook) =
                squash_commit_message(repo, state).map_err(|error| FlowError::git("prepare squash message", error))?;
            let result = if state.note_anchor.is_empty() {
                if skip_authorship_hook {
                    repo.squash_merge_with_message_skipping_authorship(&state.full_branch_name, &message)
                } else {
                    repo.squash_merge_with_message(&state.full_branch_name, &message)
                }
            } else if skip_authorship_hook {
                repo.squash_merge_allow_empty_with_message_skipping_authorship(&state.full_branch_name, &message)
            } else {
                repo.squash_merge_allow_empty_with_message(&state.full_branch_name, &message)
            };
            if result.is_ok() {
                record_prompts_after_squash(repo, state);
                record_authorship_after_squash(repo, state);
                record_messages_after_squash(repo, state)?;
            }
            if result.is_ok() && !state.note_anchor.is_empty() {
                state.note_destination =
                    repo.commit_id("HEAD").map_err(|error| FlowError::git("find squash note destination", error))?;
            }
            result
        } else {
            let source = if state.require_fast_forward {
                format!("refs/heads/{}", state.full_branch_name)
            } else {
                state.full_branch_name.clone()
            };
            let base_message = nonempty_message(&state.merge_message)
                .map(|message| expand_message(message, &state.full_branch_name, &state.parent_branch));
            let (message, skip_authorship_hook) = merge_commit_message(repo, state, base_message)
                .map_err(|error| FlowError::git("prepare merge message", error))?;
            if skip_authorship_hook {
                repo.merge_ref_skipping_authorship(
                    &source,
                    state.no_fast_forward,
                    state.require_fast_forward,
                    message.as_deref(),
                )
            } else {
                repo.merge_ref(&source, state.no_fast_forward, state.require_fast_forward, message.as_deref())
            }
        };
        if let Err(error) = result {
            if state.require_fast_forward
                && !repo
                    .is_ancestor(
                        &format!("refs/heads/{}", state.parent_branch),
                        &format!("refs/heads/{}", state.full_branch_name),
                    )
                    .map_err(|check_error| FlowError::git("check fast-forward precondition", check_error))?
            {
                state::clear(repo).map_err(|clear_error| FlowError::git("clear merge state", clear_error))?;
                repo.checkout(&state.full_branch_name).map_err(|checkout_error| {
                    FlowError::git(format!("checkout source branch '{}'", state.full_branch_name), checkout_error)
                })?;
                return Err(FlowError::NotFastForwardable {
                    parent: state.parent_branch.clone(),
                    topic: state.full_branch_name.clone(),
                });
            }
            return conflict_or_git_error(repo, &format!("merge source branch during {operation}"), error);
        }
    }
    if state.action == "finish" {
        messages::retarget_branch(repo, &state.full_branch_name, &state.parent_branch)
            .map_err(|error| FlowError::git("retarget finished branch messages", error))?;
    }
    if let Ok(commit) = repo.commit_id("HEAD") {
        let short = commit.chars().take(7).collect::<String>();
        println!("Merged '{}' into '{}' as {short}.", state.full_branch_name, state.parent_branch);
    }
    Ok(())
}

fn merge_rebased_source(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    let operation = operation_name(state);
    let base_message = nonempty_message(&state.merge_message)
        .map(|message| expand_message(message, &state.full_branch_name, &state.parent_branch));
    let (message, skip_authorship_hook) = merge_commit_message(repo, state, base_message)
        .map_err(|error| FlowError::git("prepare merge message", error))?;
    let result = if skip_authorship_hook {
        repo.merge_ref_skipping_authorship(
            &state.full_branch_name,
            state.no_fast_forward,
            state.require_fast_forward,
            message.as_deref(),
        )
    } else {
        repo.merge_ref(&state.full_branch_name, state.no_fast_forward, state.require_fast_forward, message.as_deref())
    };
    if let Err(error) = result {
        return conflict_or_git_error(repo, &format!("merge rebased source branch during {operation}"), error);
    }
    Ok(())
}

fn commit_parent_merge(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    let operation = operation_name(state);
    let base_message = nonempty_message(&state.merge_message).map_or_else(
        || format!("Merge branch '{}' into {}", state.full_branch_name, state.parent_branch),
        |message| expand_message(message, &state.full_branch_name, &state.parent_branch),
    );
    let (message, skip_authorship_hook) = merge_commit_message(repo, state, Some(base_message))
        .map_err(|error| FlowError::git("prepare merge message", error))?;
    let message = message.unwrap_or_default();
    if skip_authorship_hook {
        repo.commit_with_message_skipping_authorship(&message)
            .map_err(|error| FlowError::git(format!("commit {operation} merge"), error))
    } else {
        repo.commit_with_message(&message).map_err(|error| FlowError::git(format!("commit {operation} merge"), error))
    }
}

fn authorship_trailers(repo: &Repo, state: &MergeState) -> Vec<String> {
    if authorship::mode(repo) == AuthorshipMode::Coauthor {
        authorship::model_trailers_for_commits(repo, &state.authorship_commits)
    } else {
        Vec::new()
    }
}

pub(super) fn squash_commit_message(repo: &Repo, state: &MergeState) -> Result<(String, bool), String> {
    let trailers = authorship_trailers(repo, state);
    if trailers.is_empty() {
        return Ok((state.squash_message.clone(), false));
    }
    let message = authorship::append_model_trailers(repo, &state.squash_message, &trailers)?;
    Ok((message, true))
}

pub(super) fn merge_commit_message(
    repo: &Repo,
    state: &MergeState,
    base_message: Option<String>,
) -> Result<(Option<String>, bool), String> {
    let trailers = authorship_trailers(repo, state);
    if trailers.is_empty() {
        return Ok((base_message, false));
    }
    let message = base_message
        .unwrap_or_else(|| format!("Merge branch '{}' into {}", state.full_branch_name, state.parent_branch));
    let message = authorship::append_model_trailers(repo, &message, &trailers)?;
    Ok((Some(message), true))
}

fn create_tag(repo: &Repo, config: &Config, state: &MergeState) -> Result<(), FlowError> {
    if !state.should_tag {
        return Ok(());
    }
    let tag_message = if state.action == "finish" {
        let filtered = hooks::run_tag_message_filter(
            repo,
            &FilterContext {
                branch_type: state.branch_type.clone(),
                branch_name: state.branch_name.clone(),
                version: state.tag_name.clone(),
                tag_message: state.tag_message.clone(),
                base_branch: state.parent_branch.clone(),
                full_branch: state.full_branch_name.clone(),
                origin: config.remote.clone(),
            },
        )?;
        if filtered != state.tag_message {
            println!("Tag message filter modified the message");
        }
        filtered
    } else {
        state.tag_message.clone()
    };
    let message_file = (!state.tag_message_file.is_empty()).then(|| path::Path::new(&state.tag_message_file));
    repo.create_annotated_tag(&state.tag_name, &tag_message, message_file, state.should_sign, &state.signing_key)
        .map_err(|error| FlowError::git(format!("create tag '{}'", state.tag_name), error))?;
    println!("Created tag '{}'.", state.tag_name);
    Ok(())
}

fn update_child(repo: &Repo, config: &Config, state: &mut MergeState, child: &str) -> Result<(), FlowError> {
    let strategy = state
        .child_strategies
        .get(child)
        .filter(|strategy| !strategy.is_empty())
        .cloned()
        .or_else(|| config.branches.get(child).map(|branch| branch.downstream_strategy.clone()))
        .unwrap_or_else(|| "merge".to_owned());
    preflight::check(repo, config, &state.parent_branch, child, MergeStrategy::from_name(&strategy))?;
    println!("Updating child base branch '{child}' from '{}'...", state.parent_branch);
    state.current_child_branch = child.to_owned();
    save_state(repo, state)?;
    let strategy_name = strategy.to_ascii_lowercase();
    repo.checkout(child).map_err(|error| FlowError::git(format!("checkout child branch '{child}'"), error))?;
    let message_commits = if strategy_name == "rebase" {
        messages::capture_branch(repo, &state.parent_branch, child)
    } else {
        Vec::new()
    };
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
            repo.merge_ref(&state.parent_branch, message.is_some(), false, message.as_deref())
        }
    };
    if let Err(error) = result {
        return conflict_or_git_error(repo, "update child base branch", error);
    }
    if strategy_name == "rebase" && !message_commits.is_empty() {
        messages::map_rebased(repo, &message_commits, &state.parent_branch, child)
            .map_err(|error| FlowError::git("preserve child branch messages", error))?;
    }
    mark_child_updated(state, child);
    println!("Updated child base branch '{child}' from '{}' using {strategy_name}.", state.parent_branch);
    save_state(repo, state)
}

fn next_child(state: &MergeState) -> Option<String> {
    state.child_branches.iter().find(|child| !state.updated_branches.contains(child)).cloned()
}

fn mark_child_updated(state: &mut MergeState, child: &str) {
    if !state.updated_branches.iter().any(|updated| updated == child) {
        state.updated_branches.push(child.to_owned());
    }
    state.current_child_branch.clear();
}

pub(super) fn record_prompts_after_rebase(repo: &Repo, state: &MergeState) {
    if state.prompt_commits.is_empty() {
        return;
    }
    let _ = map_rebased(repo, &state.prompt_commits, &state.parent_branch, &state.full_branch_name);
}

pub(super) fn record_prompts_after_squash(repo: &Repo, state: &MergeState) {
    if state.prompt_commits.is_empty() {
        return;
    }
    let Ok(destination) = repo.commit_id("HEAD") else {
        return;
    };
    let _ = consolidate_onto(repo, &destination, &state.prompt_commits);
}

pub(super) fn record_authorship_after_rebase(repo: &Repo, state: &MergeState) {
    if state.authorship_commits.is_empty() {
        return;
    }
    let _ = authorship::map_rebased(repo, &state.authorship_commits, &state.parent_branch, &state.full_branch_name);
}

pub(super) fn record_authorship_after_squash(repo: &Repo, state: &MergeState) {
    if state.authorship_commits.is_empty() {
        return;
    }
    let Ok(destination) = repo.commit_id("HEAD") else {
        return;
    };
    let _ = authorship::consolidate_onto(repo, &destination, &state.authorship_commits);
}

pub(super) fn record_messages_after_rebase(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    if state.message_commits.is_empty() {
        return Ok(());
    }
    messages::map_rebased(repo, &state.message_commits, &state.parent_branch, &state.full_branch_name)
        .map_err(|error| FlowError::git("preserve branch messages", error))?;
    Ok(())
}

pub(super) fn record_messages_after_squash(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    if state.message_commits.is_empty() {
        return Ok(());
    }
    let destination =
        repo.commit_id("HEAD").map_err(|error| FlowError::git("find squash message destination", error))?;
    messages::consolidate_onto(repo, &destination, &state.message_commits)
        .map_err(|error| FlowError::git("preserve branch messages", error))?;
    Ok(())
}

fn save_state(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    state::save(repo, state).map_err(|error| FlowError::git("save merge state", error))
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
