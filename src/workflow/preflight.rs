use crate::{config::Config, errors::FlowError, git::Repo};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Strategy {
    Merge,
    Squash,
    Rebase,
}

impl Strategy {
    pub(crate) fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "rebase" => Self::Rebase,
            "squash" => Self::Squash,
            _ => Self::Merge,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }
}

pub(crate) fn check(
    repo: &Repo,
    config: &Config,
    source: &str,
    target: &str,
    strategy: Strategy,
) -> Result<(), FlowError> {
    if config.allow_unsafe_merge() {
        return Ok(());
    }
    let would_conflict = match strategy {
        Strategy::Rebase => repo.rebase_would_conflict(source, target),
        Strategy::Merge | Strategy::Squash => repo.merge_would_conflict(target, source),
    }
    .map_err(|error| FlowError::git("check for merge conflicts", error))?;
    if would_conflict {
        return Err(FlowError::MergeWouldConflict {
            source: source.to_owned(),
            target: target.to_owned(),
            strategy: strategy.name().to_owned(),
        });
    }
    Ok(())
}
