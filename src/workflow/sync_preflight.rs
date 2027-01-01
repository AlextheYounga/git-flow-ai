use crate::{
    errors::{FlowError, SyncPreflightError},
    git::{BranchSyncStatus, FetchBranchError, Repo},
};

#[derive(Clone, Copy)]
pub(crate) struct SyncPreflightRequest<'a> {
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

pub(crate) fn run(repo: &Repo, request: SyncPreflightRequest<'_>) -> Result<(), FlowError> {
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

    if should_fetch && repo.remote_exists(remote).map_err(|error| FlowError::git("check configured remote", error))? {
        let mut branches = Vec::new();
        if !parent_branch.is_empty() {
            branches.push(parent_branch);
        }
        if !topic_branch.is_empty() && !branches.contains(&topic_branch) {
            branches.push(topic_branch);
        }
        println!("Fetching {} from '{remote}'...", describe_branches(&branches));

        if !parent_branch.is_empty() {
            match repo.fetch_branch(remote, parent_branch) {
                Err(FetchBranchError::MissingRemoteRef) if check_parent_sync => {
                    println!(
                        "Remote branch '{parent_branch}' does not exist on '{remote}'; skipping parent sync check."
                    );
                    parent_ref_found = false;
                    prune_tracking_ref(repo, remote, parent_branch);
                }
                Err(FetchBranchError::MissingRemoteRef) => {
                    println!("Could not fetch base branch '{parent_branch}': remote branch not found on '{remote}'.");
                    prune_tracking_ref(repo, remote, parent_branch);
                }
                Err(FetchBranchError::Failed(error)) => {
                    println!("Warning: could not fetch base branch '{parent_branch}' from '{remote}': {error}");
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
                println!("Remote branch '{topic_branch}' does not exist on '{remote}'; skipping its sync check.");
                topic_ref_found = false;
                prune_tracking_ref(repo, remote, topic_branch);
            }
            Err(FetchBranchError::Failed(detail)) if fetch_failure_nonfatal => {
                println!("Warning: could not fetch branch '{topic_branch}' from '{remote}': {detail}");
            }
            Err(FetchBranchError::Failed(detail)) if force => {
                eprintln!("Warning: Could not fetch branch '{topic_branch}' from '{remote}': {detail}");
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
        && let Some(comparison) = repo
            .compare_branch_with_remote(topic_branch)
            .map_err(|error| FlowError::git(format!("determine sync status for branch '{topic_branch}'"), error))?
    {
        match comparison.status {
            BranchSyncStatus::Ahead if tolerate_topic_ahead => {
                println!(
                    "Note: Local branch '{topic_branch}' is {} commit(s) ahead of remote",
                    comparison.commit_count
                );
            }
            BranchSyncStatus::Behind | BranchSyncStatus::Diverged | BranchSyncStatus::Ahead => {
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
        && let Some(comparison) = repo
            .compare_branch_with_remote(parent_branch)
            .map_err(|error| FlowError::git(format!("determine sync status for branch '{parent_branch}'"), error))?
        && matches!(comparison.status, BranchSyncStatus::Behind | BranchSyncStatus::Diverged)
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

fn describe_branches(branches: &[&str]) -> String {
    match branches {
        [] => "branches".to_owned(),
        [branch] => format!("branch '{branch}'"),
        [first, second] => format!("branches '{first}' and '{second}'"),
        many => {
            let (last, rest) = many.split_last().expect("non-empty branch list");
            let quoted = rest.iter().map(|branch| format!("'{branch}'")).collect::<Vec<_>>().join(", ");
            format!("branches {quoted}, and '{last}'")
        }
    }
}

fn prune_tracking_ref(repo: &Repo, remote: &str, branch: &str) {
    if let Err(error) = repo.delete_remote_tracking_ref(remote, branch) {
        println!("Warning: could not prune stale tracking ref for '{branch}': {error}");
    }
}
