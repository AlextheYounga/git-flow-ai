use crate::{
    config::Config,
    errors::FlowError,
    git::Repo,
    merge_state::{self, MergeState},
};

use super::super::merge_workflow;

pub(super) fn can_resume_without_git_operation(state: &MergeState) -> bool {
    merge_workflow::can_resume_without_git_operation(state, "integrate_done")
}

pub(super) fn execute(repo: &Repo, config: &Config, state: MergeState) -> Result<(), FlowError> {
    let state = merge_workflow::execute(repo, config, state, "integrate_done")?;
    finish_integration(repo, &state)
}

pub(super) fn continue_operation(
    repo: &Repo,
    config: &Config,
    state: MergeState,
) -> Result<(), FlowError> {
    let state = merge_workflow::continue_operation(repo, config, state, "integrate_done")?;
    finish_integration(repo, &state)
}

pub(super) fn abort(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    merge_workflow::abort(repo, state)
}

fn finish_integration(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    repo.checkout(&state.parent_branch).map_err(|error| {
        FlowError::git(
            format!("checkout parent branch '{}'", state.parent_branch),
            error,
        )
    })?;
    merge_state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;
    println!(
        "Successfully integrated '{}' into '{}' and updated {} child base branch(es)",
        state.full_branch_name,
        state.parent_branch,
        state.updated_branches.len()
    );
    Ok(())
}
