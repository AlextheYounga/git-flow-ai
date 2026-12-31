use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, builder::BoolishValueParser};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

pub(super) fn open_repo() -> Result<(PathBuf, Repo), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    Ok((directory, repo))
}

pub(super) fn load_config_for_edit(shared: bool) -> Result<(PathBuf, Repo, Config), FlowError> {
    let (directory, repo) = open_repo()?;
    let config = if shared {
        let path = shared_config_path(&repo);
        if !path.is_file() {
            return Err(FlowError::InvalidInput(
                "no shared .gitflow file found; run 'git flow init --shared' first".to_owned(),
            ));
        }
        config::load_shared(&directory, &path)
            .map_err(|error| FlowError::git("load configuration", error))?
    } else {
        let initialized = config::is_initialized(&directory)
            .map_err(|error| FlowError::git("check if git-flow is initialized", error))?;
        if !initialized {
            return Err(FlowError::NotInitialized);
        }
        config::load_config(&directory)
            .map_err(|error| FlowError::git("load configuration", error))?
    };
    Ok((directory, repo, config))
}

pub(super) fn persist_config(
    directory: &Path,
    repo: &Repo,
    config: &Config,
    shared: bool,
) -> Result<(), String> {
    if shared {
        let path = shared_config_path(repo);
        config::save_config(directory, config, &ConfigScope::File(path.clone()))?;
        config::copy_shared_to_local(directory, &path)
    } else {
        config::save_config(directory, config, &ConfigScope::Default)
    }
}

pub(super) fn remove_branch_section(
    directory: &Path,
    repo: &Repo,
    name: &str,
    shared: bool,
) -> Result<(), String> {
    let section = format!("gitflow.branch.{name}");
    let scope = if shared {
        ConfigScope::File(shared_config_path(repo))
    } else {
        ConfigScope::Default
    };
    git::unset_config_section(directory, &section, &scope)
}

pub(super) fn canonical_branch_name(config: &Config, name: &str) -> Result<String, FlowError> {
    config
        .resolve_branch_name(name)
        .map(str::to_owned)
        .ok_or_else(|| FlowError::BranchNotFound(name.to_owned()))
}

pub(super) fn shared_config_path(repo: &Repo) -> PathBuf {
    repo.work_tree().join(".gitflow")
}

pub(super) fn validate_branch_name(directory: &Path, name: &str) -> Result<(), FlowError> {
    let valid = git::branch_name_is_valid(directory, name)
        .map_err(|error| FlowError::git("validate branch name", error))?;
    if valid {
        Ok(())
    } else {
        Err(FlowError::InvalidInput(format!(
            "invalid branch name: {name}"
        )))
    }
}

pub(super) fn validate_strategy(strategy: &str) -> Result<(), FlowError> {
    if ["none", "merge", "rebase", "squash"].contains(&strategy) {
        Ok(())
    } else {
        Err(FlowError::InvalidInput(format!(
            "invalid merge strategy: {strategy} (valid options: merge, rebase, squash)"
        )))
    }
}

pub(super) fn strategy_arg(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name("STRATEGY")
        .help("Merge strategy (none|merge|rebase|squash)")
}

pub(super) fn bool_arg(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::Set)
        .num_args(0..=1)
        .default_missing_value("true")
        .value_parser(BoolishValueParser::new())
        .help(help)
}

pub(super) fn shared_arg() -> Arg {
    Arg::new("shared")
        .long("shared")
        .action(ArgAction::SetTrue)
        .help("Edit the shared .gitflow file and re-sync local config")
}
