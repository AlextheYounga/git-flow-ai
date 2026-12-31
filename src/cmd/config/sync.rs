use clap::Command;

use crate::{config, errors::FlowError};

use super::common::{open_repo, shared_config_path};

pub(super) fn command() -> Command {
    Command::new("sync").about("Copy shared .gitflow configuration into local Git config")
}

pub(super) fn run() -> Result<(), FlowError> {
    let (directory, repo) = open_repo()?;
    let shared_path = shared_config_path(&repo);
    if !shared_path.is_file() {
        println!("No shared .gitflow configuration found; nothing to sync.");
        return Ok(());
    }

    let result = config::sync_shared_to_local(&directory, &shared_path)
        .map_err(|error| FlowError::git("sync shared configuration", error))?;
    for key in result.skipped_hook_keys {
        eprintln!(
            "Warning: skipped shared hook path {key:?}; set gitflow.shared.trustHooks=true to apply it."
        );
    }
    println!("Synced local git-flow configuration from .gitflow.");
    Ok(())
}
