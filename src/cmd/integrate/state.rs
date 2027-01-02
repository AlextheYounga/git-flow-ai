use crate::{
    config::Config,
    errors::FlowError,
    git::Repo,
    workflow::{
        self,
        state::{self, MergeState},
    },
};

pub(super) fn can_resume_without_git_operation(state: &MergeState) -> bool {
    workflow::can_resume_without_git_operation(state, "integrate_done")
}

pub(super) fn execute(repo: &Repo, config: &Config, state: MergeState) -> Result<(), FlowError> {
    let state = workflow::execute(repo, config, state, "integrate_done")?;
    finish_integration(repo, &state)
}

pub(super) fn continue_operation(repo: &Repo, config: &Config, state: MergeState) -> Result<(), FlowError> {
    let state = workflow::continue_operation(repo, config, state, "integrate_done")?;
    finish_integration(repo, &state)
}

pub(super) fn abort(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    workflow::abort(repo, state)
}

fn finish_integration(repo: &Repo, state: &MergeState) -> Result<(), FlowError> {
    repo.checkout(&state.parent_branch)
        .map_err(|error| FlowError::git(format!("checkout parent branch '{}'", state.parent_branch), error))?;
    state::clear(repo).map_err(|error| FlowError::git("clear merge state", error))?;
    println!("Integrated '{}' into '{}'.", state.full_branch_name, state.parent_branch);
    if !state.updated_branches.is_empty() {
        let updated = state.updated_branches.iter().map(|branch| format!("'{branch}'")).collect::<Vec<_>>().join(", ");
        println!("Updated child base branches: {updated}.");
    }
    Ok(())
}
