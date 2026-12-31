use std::fmt;

#[derive(Debug)]
pub enum FlowError {
    InvalidInput(String),
    AlreadyInitialized,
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
