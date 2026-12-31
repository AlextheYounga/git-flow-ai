use crate::config;
use clap::Command;

use crate::errors::FlowError;

use super::common::{open_repo, shared_config_path};

pub(super) fn command() -> Command {
    Command::new("status").about("Show whether local Git config matches shared .gitflow")
}

pub(super) fn run() -> Result<(), FlowError> {
    let (directory, repo) = open_repo()?;
    let shared_path = shared_config_path(&repo);
    if !shared_path.is_file() {
        println!("No shared .gitflow configuration found.");
        return Ok(());
    }

    let status = config::shared_status(&directory, &shared_path)
        .map_err(|error| FlowError::git("compare shared configuration", error))?;
    if let Some(key) = status.skipped_hook_key {
        println!(
            "Shared hook path {key:?} is present in .gitflow but skipped (set gitflow.shared.trustHooks=true to apply it)."
        );
    }
    if status.in_sync {
        println!("Local git-flow configuration is in sync with .gitflow.");
        return Ok(());
    }

    println!("Local git-flow configuration is out of sync with .gitflow. Differing keys:");
    for key in status.differing_keys {
        println!("  {key}");
    }
    Err(FlowError::SharedConfigDrift)
}
