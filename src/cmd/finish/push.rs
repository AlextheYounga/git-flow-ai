use crate::{config::Config, errors::FlowError, git::Repo, workflow::state::MergeState};

pub(super) fn push_finished_refs(repo: &Repo, config: &Config, state: &MergeState) -> Result<(), FlowError> {
    let push_tag = state.push_tag && state.should_tag;
    let push_notes = !state.note_anchor.is_empty();
    let wants_push = state.push_branches || push_tag || push_notes;
    if !repo.remote_exists(&config.remote).map_err(|error| FlowError::git("check configured remote", error))? {
        if wants_push {
            println!("Skipping push: remote '{}' is not configured.", config.remote);
        }
        return Ok(());
    }
    if !wants_push {
        println!("Did not push branches to '{}' (branch push is disabled; use --push).", config.remote);
        return Ok(());
    }

    if state.push_branches {
        println!("Pushing branch '{}' to '{}/{}'...", state.parent_branch, config.remote, state.parent_branch);
        repo.push_ref(&config.remote, &state.parent_branch)
            .map_err(|error| FlowError::git(format!("push branch '{}'", state.parent_branch), error))?;
        println!("Pushed branch '{}' to '{}/{}'.", state.parent_branch, config.remote, state.parent_branch);
        for branch in state.updated_branches.iter().filter(|branch| *branch != &state.parent_branch) {
            println!("Pushing branch '{branch}' to '{}/{}'...", config.remote, branch);
            repo.push_ref(&config.remote, branch)
                .map_err(|error| FlowError::git(format!("push branch '{branch}'"), error))?;
            println!("Pushed branch '{branch}' to '{}/{}'.", config.remote, branch);
        }
    } else {
        println!("Did not push branches to '{}' (branch push is disabled; use --push).", config.remote);
    }

    if push_tag {
        let tag_ref = format!("refs/tags/{}", state.tag_name);
        println!("Pushing tag '{}' to '{}'...", state.tag_name, config.remote);
        repo.push_ref(&config.remote, &tag_ref)
            .map_err(|error| FlowError::git(format!("push tag '{}'", state.tag_name), error))?;
        println!("Pushed tag '{}' to '{}'.", state.tag_name, config.remote);
    } else if state.should_tag {
        println!("Did not push tag '{}' (tag push is disabled).", state.tag_name);
    }

    if push_notes {
        println!("Synchronizing notes with '{}'...", config.remote);
        let pushed = repo.push_notes(&config.remote).map_err(|error| FlowError::git("push branch notes", error))?;
        if pushed.is_empty() {
            println!("  No local refs/notes/commits to push.");
        } else {
            for reference in pushed {
                println!("  Pushed {reference}");
            }
        }
    }
    Ok(())
}
