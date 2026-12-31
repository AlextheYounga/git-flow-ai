use crate::{
    errors::FlowError,
    git::Repo,
    hooks::{self as workflow_hooks, HookAction, HookContext},
    merge_state::MergeState,
};

pub(super) fn run_pre(
    repo: &Repo,
    state: &MergeState,
    remote: &str,
    tag_enabled: bool,
) -> Result<(), FlowError> {
    workflow_hooks::run_pre_hook(
        repo,
        HookAction::Finish,
        &HookContext {
            branch_type: state.branch_type.clone(),
            branch_name: state.branch_name.clone(),
            full_branch: state.full_branch_name.clone(),
            base_branch: state.parent_branch.clone(),
            origin: remote.to_owned(),
            version: if tag_enabled {
                state.branch_name.clone()
            } else {
                String::new()
            },
        },
    )
}

pub(super) fn run_post(repo: &Repo, state: &MergeState, remote: &str) {
    let context = HookContext {
        branch_type: state.branch_type.clone(),
        branch_name: state.branch_name.clone(),
        full_branch: state.full_branch_name.clone(),
        base_branch: state.parent_branch.clone(),
        origin: remote.to_owned(),
        version: if state.should_tag {
            state.branch_name.clone()
        } else {
            String::new()
        },
    };
    if let Some(output) = workflow_hooks::run_post_hook(repo, HookAction::Finish, &context, 0) {
        print!("{output}");
    }
}
