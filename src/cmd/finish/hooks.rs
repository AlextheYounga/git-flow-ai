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
        &finish_context(state, remote, tag_enabled),
    )
}

pub(super) fn run_post(repo: &Repo, state: &MergeState, remote: &str) {
    let context = finish_context(state, remote, state.should_tag);
    if let Some(output) = workflow_hooks::run_post_hook(repo, HookAction::Finish, &context, 0) {
        print!("{output}");
    }
}

fn finish_context(state: &MergeState, remote: &str, tag_enabled: bool) -> HookContext {
    let mut context = HookContext::for_topic_branch(
        &state.branch_type,
        &state.branch_name,
        &state.full_branch_name,
        &state.parent_branch,
        remote,
    );
    context.version = if tag_enabled {
        state.branch_name.clone()
    } else {
        String::new()
    };
    context
}
