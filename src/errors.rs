use std::fmt;

#[derive(Debug)]
pub enum FlowError {
    InvalidInput(String),
    AlreadyInitialized,
    NotInitialized,
    BranchExists(String),
    BranchNotFound(String),
    NotBaseBranch(String),
    NoParentBranch(String),
    SelfParent(String),
    NoUpstreamStrategy(String),
    NotFastForwardable { parent: String, topic: String },
    TagEnabledNoName,
    LocalBranchNotFound(String),
    RemoteBranchExists { remote: String, branch: String },
    RemoteBranchNotFound { remote: String, branch: String },
    RemoteNotConfigured { remote: String, operation: String },
    CircularDependency(String),
    BranchHasDependents { branch: String, dependent: String },
    SharedConfigDrift,
    UnresolvedConflicts,
    NoMergeInProgress,
    UpdateInProgress(String),
    MissingUserIdentity,
    NotRepository,
    RepositoryCreationDeclined,
    External(String),
    Git { operation: String, detail: String },
}

impl FlowError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::InvalidInput(_) => 2,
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
            Self::UnresolvedConflicts | Self::NoMergeInProgress | Self::UpdateInProgress(_) => 3,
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
            Self::UnresolvedConflicts => {
                formatter.write_str("there are still unresolved conflicts. Resolve them and try again")
            }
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

impl std::error::Error for FlowError {}
