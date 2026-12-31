use std::path::Path;

use crate::{
    errors::FlowError,
    git::{self, Repo},
    navigate, worktree,
};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct WorktreeCleanupOptions {
    pub keep: bool,
    pub force: bool,
}

pub(super) fn redirect_preferring_parent_worktree(
    repo: &Repo,
    branch: &str,
    parent: &str,
) -> Result<(Repo, bool), FlowError> {
    let Some(topic_worktree) = repo
        .worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?
    else {
        return Ok((repo.clone(), false));
    };
    if topic_worktree.main || !git::same_path(repo.work_tree(), &topic_worktree.path) {
        return Ok((repo.clone(), false));
    }

    let mut target = repo
        .main_work_tree()
        .map_err(|error| FlowError::git("resolve the main worktree", error))?;
    if let Some(parent_worktree) = repo
        .worktree_for_branch(parent)
        .map_err(|error| FlowError::git("look up parent worktree", error))?
        && !parent_worktree.main
    {
        target = parent_worktree.path;
    }
    let redirected =
        Repo::open(&target).map_err(|error| FlowError::git("open operation worktree", error))?;
    Ok((redirected, true))
}

pub(super) fn topic_has_separate_worktree(repo: &Repo, branch: &str) -> Result<bool, FlowError> {
    let entry = repo
        .worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?;
    Ok(entry.is_some_and(|entry| !entry.main && !git::same_path(repo.work_tree(), &entry.path)))
}

pub(super) fn preflight(
    repo: &Repo,
    branch: &str,
    options: WorktreeCleanupOptions,
) -> Result<(), FlowError> {
    let Some(entry) = repo
        .worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?
    else {
        return Ok(());
    };
    if entry.main {
        return Ok(());
    }

    if let Some(operation) = repo
        .worktree_operation_in_progress(&entry.path)
        .map_err(|error| FlowError::git("check worktree for an operation in progress", error))?
    {
        return Err(FlowError::WorktreeOperationInProgress {
            branch: branch.to_owned(),
            path: entry.path.display().to_string(),
            operation: operation.to_owned(),
        });
    }
    let managed = worktree::managed_branches(repo)
        .map_err(|error| FlowError::git("check worktree provenance", error))?
        .iter()
        .any(|candidate| candidate == branch);
    if !managed || options.keep || options.force {
        return Ok(());
    }
    let changes = repo
        .worktree_change_count(&entry.path)
        .map_err(|error| FlowError::git("check worktree for changes", error))?;
    if changes > 0 {
        return Err(FlowError::WorktreeDirty {
            branch: branch.to_owned(),
            path: entry.path.display().to_string(),
            force_flag: "--force-worktree".to_owned(),
        });
    }
    Ok(())
}

pub(super) fn free(
    repo: &Repo,
    branch: &str,
    options: WorktreeCleanupOptions,
    preferred_destination: Option<&Path>,
) -> Result<Repo, FlowError> {
    let Some(entry) = repo
        .worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?
    else {
        return Ok(repo.clone());
    };
    if entry.main {
        return Ok(repo.clone());
    }

    let managed = worktree::managed_branches(repo)
        .map_err(|error| FlowError::git("check worktree provenance", error))?
        .iter()
        .any(|candidate| candidate == branch);
    if !managed || options.keep {
        repo.detach_worktree(&entry.path)
            .map_err(|error| FlowError::git("detach worktree", error))?;
        if let Err(error) = worktree::clear_marker(repo, branch) {
            eprintln!("Warning: failed to clear worktree provenance for '{branch}': {error}");
        }
        println!(
            "Detached worktree for branch '{branch}' at {} (kept)",
            entry.path.display()
        );
        return Ok(repo.clone());
    }

    let main = repo
        .main_work_tree()
        .map_err(|error| FlowError::git("resolve the main worktree", error))?;
    let destination = match preferred_destination {
        Some(path) => path.to_owned(),
        None => main.clone(),
    };
    let stranded = std::env::current_dir()
        .ok()
        .is_some_and(|current| git::is_within(&current, &entry.path));
    let destination_file = stranded.then(navigate::destination_file).flatten();
    let operation_repo = if git::same_path(repo.work_tree(), &entry.path) {
        Repo::open(&main).map_err(|error| FlowError::git("open the main worktree", error))?
    } else {
        repo.clone()
    };

    operation_repo
        .remove_worktree(&entry.path, options.force)
        .map_err(|error| FlowError::git("remove worktree", error))?;
    if let Err(error) = worktree::clear_marker(&operation_repo, branch) {
        eprintln!("Warning: failed to clear worktree provenance for '{branch}': {error}");
    }
    if let Some(destination_file) = destination_file
        && let Err(error) = navigate::write_destination_to(&destination_file, &destination)
    {
        eprintln!("Warning: {error}");
    }
    println!(
        "Removed worktree for branch '{branch}' at {}",
        entry.path.display()
    );
    Ok(operation_repo)
}

pub(super) fn parent_worktree_path(
    repo: &Repo,
    branch: &str,
) -> Result<Option<std::path::PathBuf>, FlowError> {
    repo.worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up parent worktree", error))
        .map(|entry| entry.map(|entry| entry.path))
}
