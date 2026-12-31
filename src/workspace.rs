use std::{env, path::PathBuf};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::Repo,
};

pub(crate) struct Workspace {
    pub directory: PathBuf,
    pub repo: Repo,
    pub config: Config,
}

impl Workspace {
    pub(crate) fn open_initialized() -> Result<Self, FlowError> {
        let directory =
            env::current_dir().map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
        let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
        if !config::is_initialized(&directory)
            .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
        {
            return Err(FlowError::NotInitialized);
        }
        let config = config::load_config(&directory).map_err(|error| FlowError::git("load configuration", error))?;
        Ok(Self { directory, repo, config })
    }
}
