use crate::{config::Config, errors::FlowError, git::Repo, merge_state::MergeState};

pub(super) fn push_finished_refs(
    repo: &Repo,
    config: &Config,
    state: &MergeState,
) -> Result<(), FlowError> {
    let push_tag = state.push_tag && state.should_tag;
    let push_notes = !state.note_anchor.is_empty();
    if !state.push_branches && !push_tag && !push_notes {
        return Ok(());
    }
    if !repo
        .remote_exists(&config.remote)
        .map_err(|error| FlowError::git("check configured remote", error))?
    {
        println!(
            "Note: Remote '{}' not configured, skipping push",
            config.remote
        );
        return Ok(());
    }

    println!("Pushing to remote '{}'...", config.remote);
    if state.push_branches {
        repo.push_ref(&config.remote, &state.parent_branch)
            .map_err(|error| {
                FlowError::git(format!("push branch '{}'", state.parent_branch), error)
            })?;
        println!(
            "  {} -> {}/{}",
            state.parent_branch, config.remote, state.parent_branch
        );
        for branch in state
            .updated_branches
            .iter()
            .filter(|branch| *branch != &state.parent_branch)
        {
            repo.push_ref(&config.remote, branch)
                .map_err(|error| FlowError::git(format!("push branch '{branch}'"), error))?;
            println!("  {branch} -> {}/{}", config.remote, branch);
        }
    }

    if push_tag {
        let tag_ref = format!("refs/tags/{}", state.tag_name);
        repo.push_ref(&config.remote, &tag_ref)
            .map_err(|error| FlowError::git(format!("push tag '{}'", state.tag_name), error))?;
        println!("  {} (tag) -> {}", state.tag_name, config.remote);
    }
    if push_notes {
        repo.push_notes(&config.remote)
            .map_err(|error| FlowError::git("push branch notes", error))?;
    }
    Ok(())
}
