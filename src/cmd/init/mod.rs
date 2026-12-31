mod options;
mod setup;

use std::{
    io::{self, IsTerminal, Write},
    path::Path,
};

use clap::{ArgMatches, Command};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

use self::{options::InitOptions, setup::*};

pub fn command() -> Command {
    options::command()
}

pub fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let options = InitOptions::from_matches(matches);
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let scope = options.selected_scope(&directory)?;
    let stdin_is_interactive = std::env::var("GIT_FLOW_ASSUME_INTERACTIVE")
        .is_ok_and(|value| value == "1")
        || io::stdin().is_terminal();
    let stdin = io::stdin();
    let mut input = stdin.lock();

    let mut repo = Repo::open(&directory).ok();
    let create_repository = match (
        repo.is_some(),
        options.create_repository,
        stdin_is_interactive,
    ) {
        (true, _, _) => false,
        (false, true, _) => true,
        (false, false, true) => {
            if confirm_create_repository(&mut input)? {
                true
            } else {
                return Err(FlowError::RepositoryCreationDeclined);
            }
        }
        (false, false, false) => return Err(FlowError::NotRepository),
    };

    let shared_path = shared_config_path(&directory, repo.as_ref());
    if options.shared && !options.force && shared_path.exists() {
        eprintln!(
            "Git-flow is already configured via the shared .gitflow file. Use --force to rewrite it."
        );
        return Err(FlowError::AlreadyInitialized);
    }

    let initialized_scope = if options.shared {
        None
    } else {
        initialized_scope(&directory, &scope)
    };
    if let Some(source_scope) = &initialized_scope
        && !options.force
    {
        let message = configured_message(&scope, source_scope);
        if options.is_non_interactive() {
            eprintln!("{message}");
            return Err(FlowError::AlreadyInitialized);
        }

        println!("{message}");
        print!("Do you want to reconfigure? [y/N]: ");
        let _ = io::stdout().flush();
        let answer = read_line(&mut input)?;
        if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
            println!("Reconfiguration cancelled.");
            return Ok(());
        }
    }
    if initialized_scope.is_some() && options.force {
        println!("Reconfiguring git-flow (--force specified)...");
    }

    let mut config = resolve_configuration(&options, &directory, repo.is_some(), &mut input)?;
    config::apply_overrides(&mut config, &options.overrides());

    if create_repository {
        let trunk = config.trunk_branch().ok_or_else(|| {
            FlowError::InvalidInput(
                "cannot create a repository: the resolved configuration has no trunk branch"
                    .to_owned(),
            )
        })?;
        if !valid_branch_name(&directory, trunk) {
            return Err(FlowError::InvalidInput(format!(
                "invalid branch name: {trunk}"
            )));
        }
        let output = git::init_repository(&directory, trunk)
            .map_err(|error| FlowError::git("initialize git repository", error))?;
        if !output.is_empty() {
            println!("{output}");
        }
        repo = Some(
            Repo::open(&directory)
                .map_err(|error| FlowError::git("open created repository", error))?,
        );
    }
    let repo = repo.ok_or(FlowError::NotRepository)?;

    if options.create_branches
        && !repo
            .has_commits()
            .map_err(|error| FlowError::git("check repository commits", error))?
        && !repo
            .has_user_identity()
            .map_err(|error| FlowError::git("check git user identity", error))?
    {
        return Err(FlowError::MissingUserIdentity);
    }

    save_configuration(&directory, &config, &options, &scope, &shared_path)?;
    if options.create_branches {
        create_base_branches(&repo, &config)?;
    }
    println!("Git flow has been initialized");
    Ok(())
}

fn resolve_configuration(
    options: &InitOptions,
    directory: &Path,
    has_repository: bool,
    input: &mut impl std::io::BufRead,
) -> Result<Config, FlowError> {
    if has_repository
        && !options.defaults
        && options.preset.is_empty()
        && !options.custom
        && !options.has_config_overrides()
        && config::avh_config_exists(directory)
            .map_err(|error| FlowError::git("check git-flow-avh configuration", error))?
    {
        println!("Found existing git-flow-avh configuration, importing...");
        let config = config::import_avh_config(directory)
            .map_err(|error| FlowError::git("import git-flow-avh configuration", error))?;
        println!("Successfully imported git-flow-avh configuration");
        return Ok(config);
    }

    if !options.preset.is_empty() {
        println!("Initializing git-flow with {} preset", options.preset);
        return Ok(config::preset_config(&options.preset));
    }
    if options.custom {
        println!("Initializing git-flow with custom configuration");
        return Ok(custom_configuration(input));
    }
    if options.defaults {
        println!("Initializing git-flow with default settings");
        return Ok(config::default_config());
    }
    if options.has_config_overrides() {
        println!("Initializing git-flow");
        return Ok(config::default_config());
    }

    let overrides = interactive_overrides(input)?;
    let mut config = config::default_config();
    config::apply_overrides(&mut config, &overrides);
    Ok(config)
}

fn save_configuration(
    directory: &Path,
    config: &Config,
    options: &InitOptions,
    scope: &ConfigScope,
    shared_path: &Path,
) -> Result<(), FlowError> {
    if options.shared {
        if options.force && shared_path.exists() {
            std::fs::remove_file(shared_path)
                .map_err(|error| FlowError::git("remove existing .gitflow", error.to_string()))?;
        }
        let shared_scope = ConfigScope::File(shared_path.to_path_buf());
        config::save_config(directory, config, &shared_scope)
            .map_err(|error| FlowError::git("save shared configuration", error))?;
        config::mark_initialized(directory, &shared_scope)
            .map_err(|error| FlowError::git("mark shared configuration as initialized", error))?;

        let entries = git::read_config_entries(directory, "^gitflow\\.", &shared_scope)
            .map_err(|error| FlowError::git("read shared configuration", error))?;
        for (key, value) in entries {
            git::write_config(directory, &key, &value, &ConfigScope::Local).map_err(|error| {
                FlowError::git("copy shared configuration into local config", error)
            })?;
        }
        return Ok(());
    }

    config::save_config(directory, config, scope)
        .map_err(|error| FlowError::git("save configuration", error))?;
    config::mark_initialized(directory, scope)
        .map_err(|error| FlowError::git("mark repository as initialized", error))?;
    Ok(())
}
