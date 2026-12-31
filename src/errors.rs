use std::fmt;

use crate::{config::ALLOW_UNSAFE_MERGE_KEY, git::BranchSyncStatus};

#[derive(Debug)]
pub(crate) enum SyncPreflightError {
    TopicNotInSync {
        branch: String,
        tracking_branch: String,
        status: BranchSyncStatus,
        commit_count: usize,
        branch_type: String,
        short_name: String,
        operation: String,
    },
    ParentNotInSync {
        branch: String,
        tracking_branch: String,
        status: BranchSyncStatus,
        commit_count: usize,
    },
    FetchFailed {
        remote: String,
        branch: String,
        detail: String,
    },
}

impl SyncPreflightError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::FetchFailed { .. } => 3,
            Self::TopicNotInSync { .. } | Self::ParentNotInSync { .. } => 6,
        }
    }
}

impl fmt::Display for SyncPreflightError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TopicNotInSync {
                branch,
                tracking_branch,
                status,
                commit_count,
                branch_type,
                short_name,
                operation,
            } => {
                let relationship = match status {
                    BranchSyncStatus::Diverged => {
                        format!("has diverged from '{tracking_branch}'")
                    }
                    BranchSyncStatus::Behind => format!("is behind '{tracking_branch}'"),
                    BranchSyncStatus::Ahead => format!("is ahead of '{tracking_branch}'"),
                    BranchSyncStatus::Equal => format!("is in sync with '{tracking_branch}'"),
                };
                let verb = if operation == "delete" {
                    "delete"
                } else {
                    "finish"
                };
                let consequence = if *status == BranchSyncStatus::Diverged && operation == "delete"
                {
                    "The local and remote branches each have commits the other does not. Deleting now would drop local-only commits."
                } else if *status == BranchSyncStatus::Diverged {
                    "The local and remote branches each have commits the other does not. Finishing now would discard remote-only commits."
                } else if *status == BranchSyncStatus::Behind && operation == "delete" {
                    "The remote branch has commits not present locally. Deleting now would drop the local branch before those changes are integrated."
                } else if *status == BranchSyncStatus::Ahead {
                    "The local branch has unpublished commits."
                } else {
                    "The remote branch has commits not present locally. Finishing now would discard those changes."
                };
                let command = format!("git flow {branch_type} {operation} --force {short_name}");
                write!(
                    formatter,
                    "local branch '{branch}' {relationship} by {commit_count} commit(s).\n\n{consequence}\n\nPull the remote changes first, or {verb} anyway with '{command}'."
                )
            }
            Self::ParentNotInSync {
                branch,
                tracking_branch,
                status,
                commit_count,
            } => {
                let relationship = match status {
                    BranchSyncStatus::Diverged => {
                        format!("has diverged from '{tracking_branch}' by {commit_count} commit(s)")
                    }
                    BranchSyncStatus::Behind => {
                        format!("is {commit_count} commit(s) behind '{tracking_branch}'")
                    }
                    BranchSyncStatus::Ahead => {
                        format!("is {commit_count} commit(s) ahead of '{tracking_branch}'")
                    }
                    BranchSyncStatus::Equal => {
                        format!("is in sync with '{tracking_branch}'")
                    }
                };
                write!(
                    formatter,
                    "base branch '{branch}' {relationship}.\n\nFinishing would merge onto a stale base. Update '{branch}' or pass --force to finish anyway."
                )
            }
            Self::FetchFailed {
                remote,
                branch,
                detail,
            } => write!(
                formatter,
                "failed to fetch '{branch}' from remote '{remote}': {detail}\n\nUse --no-fetch to rely on cached tracking data, or --force to skip the sync check."
            ),
        }
    }
}

#[derive(Debug)]
pub enum FlowError {
    InvalidInput(String),
    InvalidCommandArgument(String),
    AlreadyInitialized,
    NotInitialized,
    BranchExists(String),
    BranchNotFound(String),
    NotBaseBranch(String),
    NoParentBranch(String),
    SelfParent(String),
    NoUpstreamStrategy(String),
    NotFastForwardable {
        parent: String,
        topic: String,
    },
    TagEnabledNoName,
    LocalBranchNotFound(String),
    RemoteBranchExists {
        remote: String,
        branch: String,
    },
    RemoteBranchNotFound {
        remote: String,
        branch: String,
    },
    RemoteNotConfigured {
        remote: String,
        operation: String,
    },
    CircularDependency(String),
    BranchHasDependents {
        branch: String,
        dependent: String,
    },
    SharedConfigDrift,
    WorktreePathOccupied(String),
    WorktreeRemovalRefused {
        path: String,
        reason: String,
    },
    WorktreeExists {
        branch: String,
        path: String,
    },
    BranchCheckedOutElsewhere {
        branch: String,
        path: String,
    },
    WorktreeNotFound(String),
    MainWorktree {
        operation: String,
        path: String,
    },
    WorktreeDirty {
        branch: String,
        path: String,
        force_flag: String,
    },
    WorktreeOperationInProgress {
        branch: String,
        path: String,
        operation: String,
    },
    RebaseWorktree {
        branch: String,
        path: String,
    },
    ChildBranchWorktree {
        branch: String,
        path: String,
    },
    SyncPreflight(Box<SyncPreflightError>),
    MergeWouldConflict {
        source: String,
        target: String,
        strategy: String,
    },
    UnresolvedConflicts,
    NoMergeInProgress,
    UpdateInProgress(String),
    MissingUserIdentity,
    NotRepository,
    RepositoryCreationDeclined,
    External(String),
    Git {
        operation: String,
        detail: String,
    },
}

impl FlowError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::InvalidInput(_) => 2,
            Self::InvalidCommandArgument(_) => 1,
            Self::BranchExists(_) => 4,
            Self::RemoteBranchExists { .. } => 4,
            Self::BranchNotFound(_) => 5,
            Self::NotBaseBranch(_)
            | Self::NoParentBranch(_)
            | Self::SelfParent(_)
            | Self::NoUpstreamStrategy(_) => 6,
            Self::NotFastForwardable { .. } => 6,
            Self::TagEnabledNoName => 2,
            Self::LocalBranchNotFound(_) => 5,
            Self::RemoteBranchNotFound { .. } => 5,
            Self::RemoteNotConfigured { .. } => 3,
            Self::NotInitialized => 1,
            Self::CircularDependency(_) => 6,
            Self::BranchHasDependents { .. } => 6,
            Self::SharedConfigDrift => 6,
            Self::WorktreePathOccupied(_) => 6,
            Self::WorktreeRemovalRefused { .. } => 6,
            Self::WorktreeExists { .. } => 4,
            Self::BranchCheckedOutElsewhere { .. }
            | Self::MainWorktree { .. }
            | Self::WorktreeDirty { .. }
            | Self::WorktreeOperationInProgress { .. }
            | Self::RebaseWorktree { .. }
            | Self::ChildBranchWorktree { .. } => 6,
            Self::WorktreeNotFound(_) => 5,
            Self::SyncPreflight(error) => error.exit_code(),
            Self::MergeWouldConflict { .. }
            | Self::UnresolvedConflicts
            | Self::NoMergeInProgress
            | Self::UpdateInProgress(_) => 3,
            Self::AlreadyInitialized | Self::MissingUserIdentity => 6,
            Self::NotRepository | Self::RepositoryCreationDeclined | Self::External(_) => 3,
            Self::Git { .. } => 3,
        }
    }

    pub fn git(operation: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Git {
            operation: operation.into(),
            detail: detail.into(),
        }
    }
}

impl fmt::Display for FlowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(message) => formatter.write_str(message),
            Self::InvalidCommandArgument(message) => formatter.write_str(message),
            Self::AlreadyInitialized => formatter.write_str(
                "git-flow is already initialized in this repository. Use --force to reconfigure",
            ),
            Self::NotInitialized => {
                formatter.write_str("git flow is not initialized (run 'git flow init' first)")
            }
            Self::BranchExists(name) => write!(formatter, "branch '{name}' already exists"),
            Self::BranchNotFound(name) => {
                write!(formatter, "start point branch '{name}' does not exist")
            }
            Self::NotBaseBranch(name) => write!(
                formatter,
                "branch '{name}' is not a base branch; 'git flow integrate' applies only to base branches (use 'git flow finish' for topic branches)"
            ),
            Self::NoParentBranch(name) => {
                write!(formatter, "branch '{name}' has no configured parent branch to integrate into")
            }
            Self::SelfParent(name) => write!(formatter, "cannot integrate branch '{name}' into itself"),
            Self::NoUpstreamStrategy(name) => write!(
                formatter,
                "branch '{name}' has no upstream merge strategy configured to integrate with"
            ),
            Self::NotFastForwardable { parent, topic } => write!(
                formatter,
                "cannot fast-forward '{parent}' to '{topic}': --ff-only requires the parent to be an ancestor of the topic branch"
            ),
            Self::TagEnabledNoName => formatter.write_str(
                "tagging is enabled but no tag name was provided; supply a name with --tag <name> or configure integrate.tagname",
            ),
            Self::LocalBranchNotFound(name) => {
                write!(formatter, "local branch '{name}' does not exist")
            }
            Self::RemoteBranchExists { remote, branch } => {
                write!(formatter, "branch '{branch}' already exists on remote '{remote}'")
            }
            Self::RemoteBranchNotFound { remote, branch } => {
                write!(formatter, "branch '{branch}' not found on remote '{remote}'")
            }
            Self::RemoteNotConfigured { remote, operation } => {
                write!(
                    formatter,
                    "No remote '{remote}' configured. Cannot {operation}."
                )
            }
            Self::CircularDependency(name) => {
                write!(formatter, "circular dependency detected for branch '{name}'")
            }
            Self::BranchHasDependents { branch, dependent } => write!(
                formatter,
                "cannot delete branch '{branch}': branch '{dependent}' depends on it"
            ),
            Self::SharedConfigDrift => formatter.write_str("shared configuration has drifted"),
            Self::WorktreePathOccupied(path) => {
                write!(
                    formatter,
                    "path {path} already exists and is not empty; move it aside or choose another location"
                )
            }
            Self::WorktreeRemovalRefused { path, reason } => {
                write!(formatter, "refusing to remove {path} because {reason}")
            }
            Self::WorktreeExists { branch, path } => write!(
                formatter,
                "a worktree for branch '{branch}' already exists at {path}"
            ),
            Self::BranchCheckedOutElsewhere { branch, path } => write!(
                formatter,
                "branch '{branch}' is already checked out at {path}; a branch cannot be checked out in two worktrees"
            ),
            Self::WorktreeNotFound(branch) => {
                write!(formatter, "there is no worktree for branch '{branch}'")
            }
            Self::MainWorktree { operation, path } => write!(
                formatter,
                "refusing to {operation} the main worktree at {path}: git-flow never removes or detaches the main worktree"
            ),
            Self::WorktreeDirty {
                branch,
                path,
                force_flag,
            } => write!(
                formatter,
                "worktree for branch '{branch}' at {path} has uncommitted or untracked changes; commit them or pass {force_flag} to discard them"
            ),
            Self::WorktreeOperationInProgress {
                branch,
                path,
                operation,
            } => write!(
                formatter,
                "worktree for branch '{branch}' at {path} has a {operation} in progress; resolve or abort it there before finishing or deleting the branch"
            ),
            Self::RebaseWorktree { branch, path } => write!(
                formatter,
                "cannot finish '{branch}' with the rebase strategy: it has its own worktree at {path}; use --merge or --squash instead, or remove that worktree first ('git flow worktree remove {branch}')"
            ),
            Self::ChildBranchWorktree { branch, path } => write!(
                formatter,
                "cannot finish: child base branch '{branch}' has its own worktree at {path}, which this finish cannot check out; remove or detach that worktree first ('git flow worktree remove {branch}')"
            ),
            Self::SyncPreflight(error) => write!(formatter, "{error}"),
            Self::MergeWouldConflict {
                source,
                target,
                strategy,
            } => {
                let action = match strategy.as_str() {
                    "rebase" => format!("rebasing '{source}' onto '{target}'"),
                    "squash" => format!("squashing '{source}' into '{target}'"),
                    _ => format!("merging '{source}' into '{target}'"),
                };
                write!(
                    formatter,
                    "{action} would result in conflicts; resolve them first, or set '{ALLOW_UNSAFE_MERGE_KEY}=true' to allow unsafe merges"
                )
            }
            Self::UnresolvedConflicts => formatter.write_str(
                "there are still unresolved conflicts. Resolve them and run the command again with --continue, or abort the operation with --abort",
            ),
            Self::NoMergeInProgress => {
                formatter.write_str("no merge in progress. Nothing to continue or abort")
            }
            Self::UpdateInProgress(branch) => write!(
                formatter,
                "an update operation is already in progress for '{branch}'. Resolve it with 'git flow update --continue' or 'git flow update --abort'"
            ),
            Self::MissingUserIdentity => formatter.write_str(
                "git user identity is not configured. Set it before running git flow init:\n\
                 \x20 git config --global user.name \"Your Name\"\n\
                 \x20 git config --global user.email \"you@example.com\"",
            ),
            Self::NotRepository => formatter.write_str(
                "failed to check if git repository: not a git repository. Please run 'git init' first",
            ),
            Self::RepositoryCreationDeclined => formatter.write_str(
                "no git repository. Run 'git init' first, or re-run with --init",
            ),
            Self::External(message) => formatter.write_str(message),
            Self::Git { operation, detail } => {
                write!(formatter, "failed to {operation}: {detail}")
            }
        }
    }
}

impl From<SyncPreflightError> for FlowError {
    fn from(error: SyncPreflightError) -> Self {
        Self::SyncPreflight(Box::new(error))
    }
}

impl std::error::Error for FlowError {}
