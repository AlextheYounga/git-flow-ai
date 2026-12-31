use crate::{
    errors::{FlowError, SyncPreflightError},
    git::{BranchSyncStatus, FetchBranchError, Repo},
};

pub(super) struct SyncPreflightRequest<'a> {
    pub remote: &'a str,
    pub branch_type: &'a str,
    pub topic_branch: &'a str,
    pub short_name: &'a str,
    pub parent_branch: &'a str,
    pub operation: &'a str,
    pub should_fetch: bool,
    pub force: bool,
    pub tolerate_topic_ahead: bool,
    pub fetch_failure_nonfatal: bool,
    pub fast_forward_parent: bool,
    pub check_parent_sync: bool,
}

pub(super) fn run(repo: &Repo, request: SyncPreflightRequest<'_>) -> Result<(), FlowError> {
    let SyncPreflightRequest {
        remote,
        branch_type,
        topic_branch,
        short_name,
        parent_branch,
        operation,
        should_fetch,
        force,
        tolerate_topic_ahead,
        fetch_failure_nonfatal,
        fast_forward_parent,
        check_parent_sync,
    } = request;
    let mut topic_ref_found = true;
    let mut parent_ref_found = true;

    if should_fetch
        && repo
            .remote_exists(remote)
            .map_err(|error| FlowError::git("check configured remote", error))?
    {
        println!("Fetching from remote '{remote}'...");

        if !parent_branch.is_empty() {
            match repo.fetch_branch(remote, parent_branch) {
                Err(FetchBranchError::MissingRemoteRef) if check_parent_sync => {
                    println!(
                        "Note: Remote branch for base '{parent_branch}' not found; skipping parent sync check"
                    );
                    parent_ref_found = false;
                    prune_tracking_ref(repo, remote, parent_branch);
                }
                Err(FetchBranchError::MissingRemoteRef) => {
                    println!(
                        "Note: Could not fetch base branch '{parent_branch}': remote ref not found"
                    );
                    prune_tracking_ref(repo, remote, parent_branch);
                }
                Err(FetchBranchError::Failed(error)) => {
                    println!("Note: Could not fetch base branch '{parent_branch}': {error}");
                }
                Ok(()) if fast_forward_parent => {
                    if repo.current_branch().ok().flatten().as_deref() == Some(parent_branch) {
                        let remote_parent = format!("{remote}/{parent_branch}");
                        if let Err(error) = repo.merge_ref(&remote_parent, false, true, None) {
                            println!("Note: Could not fast-forward '{parent_branch}': {error}");
                        }
                    }
                }
                Ok(()) => {}
            }
        }

        match repo.fetch_branch(remote, topic_branch) {
            Ok(()) => {}
            Err(FetchBranchError::MissingRemoteRef) => {
                println!("Note: Remote branch for '{topic_branch}' not found; skipping sync check");
                topic_ref_found = false;
                prune_tracking_ref(repo, remote, topic_branch);
            }
            Err(FetchBranchError::Failed(detail)) if fetch_failure_nonfatal => {
                println!("Note: Could not fetch topic branch '{topic_branch}': {detail}");
            }
            Err(FetchBranchError::Failed(detail)) if force => {
                eprintln!("Warning: Could not fetch topic branch '{topic_branch}': {detail}");
            }
            Err(FetchBranchError::Failed(detail)) => {
                return Err(SyncPreflightError::FetchFailed {
                    remote: remote.to_owned(),
                    branch: topic_branch.to_owned(),
                    detail,
                }
                .into());
            }
        }
    }

    if !force
        && topic_ref_found
        && let Some(comparison) =
            repo.compare_branch_with_remote(topic_branch)
                .map_err(|error| {
                    FlowError::git(
                        format!("determine sync status for branch '{topic_branch}'"),
                        error,
                    )
                })?
    {
        match comparison.status {
            BranchSyncStatus::Behind | BranchSyncStatus::Diverged => {
                return Err(SyncPreflightError::TopicNotInSync {
                    branch: topic_branch.to_owned(),
                    tracking_branch: comparison.tracking_branch,
                    status: comparison.status,
                    commit_count: comparison.commit_count,
                    branch_type: branch_type.to_owned(),
                    short_name: short_name.to_owned(),
                    operation: operation.to_owned(),
                }
                .into());
            }
            BranchSyncStatus::Ahead if tolerate_topic_ahead => println!(
                "Note: Local branch '{topic_branch}' is {} commit(s) ahead of remote",
                comparison.commit_count
            ),
            BranchSyncStatus::Ahead => {
                return Err(SyncPreflightError::TopicNotInSync {
                    branch: topic_branch.to_owned(),
                    tracking_branch: comparison.tracking_branch,
                    status: comparison.status,
                    commit_count: comparison.commit_count,
                    branch_type: branch_type.to_owned(),
                    short_name: short_name.to_owned(),
                    operation: operation.to_owned(),
                }
                .into());
            }
            BranchSyncStatus::Equal => {}
        }
    }

    if !force
        && check_parent_sync
        && !parent_branch.is_empty()
        && parent_ref_found
        && let Some(comparison) =
            repo.compare_branch_with_remote(parent_branch)
                .map_err(|error| {
                    FlowError::git(
                        format!("determine sync status for branch '{parent_branch}'"),
                        error,
                    )
                })?
        && matches!(
            comparison.status,
            BranchSyncStatus::Behind | BranchSyncStatus::Diverged
        )
    {
        return Err(SyncPreflightError::ParentNotInSync {
            branch: parent_branch.to_owned(),
            tracking_branch: comparison.tracking_branch,
            status: comparison.status,
            commit_count: comparison.commit_count,
        }
        .into());
    }

    Ok(())
}

fn prune_tracking_ref(repo: &Repo, remote: &str, branch: &str) {
    if let Err(error) = repo.delete_remote_tracking_ref(remote, branch) {
        println!("Note: Could not prune stale tracking ref for '{branch}': {error}");
    }
}
