use std::path::Path;

use crate::{
    config,
    git::{self, Repo},
    harness,
};

fn short_id(id: &str) -> &str {
    &id[..id.len().min(7)]
}

pub(crate) fn start_reminder(branch: &str, anchor: &str) -> String {
    format!(
        "Note reminder: created note anchor {} for branch '{branch}'. Record its intent and material decisions in the planning note as they emerge.",
        short_id(anchor)
    )
}

pub(crate) fn finish_reminder(repo: &Repo, branch: &str, anchor: &str) -> Result<Option<String>, String> {
    let note = repo.read_note(git::COMMIT_NOTES_REF, anchor)?;
    if note.as_deref().is_some_and(|note| !note.trim().is_empty()) {
        return Ok(None);
    }
    Ok(Some(format!(
        "Note reminder: branch '{branch}' has an empty planning note at {}. Update the planning note before integration.",
        short_id(anchor)
    )))
}

fn commit_reminder(branch: &str, anchor: &str) -> String {
    format!(
        "Note reminder: branch '{branch}' has a planning note at {}. Update it if this work introduced durable decisions, constraints, or learnings.",
        short_id(anchor)
    )
}

/// Build a reminder for an ordinary commit when a known agent harness is
/// detected and the current topic branch already has a planning note on its
/// anchor. Always returns no reminder on lookup failures so commit hooks fail
/// open.
pub(crate) fn commit_hook_reminder() -> Option<String> {
    if !harness::agent_detected() {
        return None;
    }
    let repo = Repo::open(Path::new(".")).ok()?;
    let branch = repo.current_branch().ok()??;
    let config = config::load_config(repo.work_tree()).ok()?;
    let branch_config = config
        .branches
        .values()
        .filter(|branch_config| {
            branch_config.branch_type == "topic"
                && (branch_config.prefix.is_empty() || branch.starts_with(&branch_config.prefix))
        })
        .max_by_key(|branch_config| branch_config.prefix.len())?;
    let anchor = repo.note_anchor(&branch, &branch_config.parent).ok()?;
    if anchor.is_empty() {
        return None;
    }
    let note = repo.read_note(git::COMMIT_NOTES_REF, &anchor).ok()??;
    if note.trim().is_empty() {
        return None;
    }
    Some(commit_reminder(&branch, &anchor))
}
