use clap::{Arg, ArgMatches, Command};

use crate::{
    config::{self, BranchConfig, Config},
    errors::FlowError,
    git::{self, ConfigScope},
};

use super::common::{
    bool_arg, load_config_for_edit, persist_config, shared_arg, shared_config_path, strategy_arg,
    validate_branch_name, validate_strategy,
};

pub(super) fn command() -> Command {
    Command::new("add")
        .about("Add base branch or topic branch type configuration")
        .subcommand(
            Command::new("base")
                .about("Add a base branch configuration")
                .arg(Arg::new("name").required(true))
                .arg(Arg::new("parent"))
                .arg(strategy_arg("upstream-strategy"))
                .arg(strategy_arg("downstream-strategy"))
                .arg(bool_arg("auto-update", "Auto-update from parent on finish"))
                .arg(shared_arg()),
        )
        .subcommand(
            Command::new("topic")
                .about("Add a topic branch type configuration")
                .arg(Arg::new("name").required(true))
                .arg(Arg::new("parent").required(true))
                .arg(Arg::new("prefix").long("prefix").value_name("PREFIX"))
                .arg(
                    Arg::new("starting-point")
                        .long("starting-point")
                        .value_name("BRANCH"),
                )
                .arg(strategy_arg("upstream-strategy"))
                .arg(strategy_arg("downstream-strategy"))
                .arg(bool_arg("tag", "Create tags on finish"))
                .arg(shared_arg()),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("base", arguments)) => add_base(arguments),
        Some(("topic", arguments)) => add_topic(arguments),
        None => {
            let mut command = command();
            command
                .print_help()
                .map_err(|error| FlowError::git("print config add help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered config add type: {name}"
        ))),
    }
}

fn add_base(matches: &ArgMatches) -> Result<(), FlowError> {
    let name = positional(matches, "name");
    let parent = matches
        .get_one::<String>("parent")
        .map_or("", String::as_str);
    let upstream = matches
        .get_one::<String>("upstream-strategy")
        .map_or("", String::as_str);
    let downstream = matches
        .get_one::<String>("downstream-strategy")
        .map_or("", String::as_str);
    let auto_update = matches
        .get_one::<bool>("auto-update")
        .copied()
        .unwrap_or(false);
    let shared = matches.get_flag("shared");
    let (directory, repo, mut config) = load_config_for_edit(shared)?;

    validate_branch_name(&directory, name)?;
    if let Some(canonical) = config.resolve_branch_name(name) {
        return Err(FlowError::BranchExists(canonical.to_owned()));
    }
    let parent = if parent.is_empty() {
        String::new()
    } else {
        config
            .resolve_branch_name(parent)
            .ok_or_else(|| FlowError::BranchNotFound(parent.to_owned()))?
            .to_owned()
    };
    if has_cycle(&config, name, &parent) {
        return Err(FlowError::CircularDependency(name.to_owned()));
    }
    let upstream = default_strategy(upstream);
    let downstream = default_strategy(downstream);
    validate_strategy(upstream)?;
    validate_strategy(downstream)?;

    config.branches.insert(
        name.to_owned(),
        BranchConfig {
            branch_type: "base".to_owned(),
            parent: parent.clone(),
            upstream_strategy: upstream.to_owned(),
            downstream_strategy: downstream.to_owned(),
            auto_update,
            ..BranchConfig::default()
        },
    );
    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;

    if !repo
        .branch_exists(name)
        .map_err(|error| FlowError::git("check whether branch exists", error))?
    {
        if let Err(error) = repo.create_branch(name, &parent) {
            let section = format!("gitflow.branch.{name}");
            let rollback = if shared {
                let path = shared_config_path(&repo);
                git::unset_config_section(&directory, &section, &ConfigScope::File(path.clone()))
                    .and_then(|()| config::copy_shared_to_local(&directory, &path))
            } else {
                git::unset_config_section(&directory, &section, &ConfigScope::Default)
            };
            let error = match rollback {
                Ok(()) => error,
                Err(rollback_error) => {
                    format!("{error}; failed to roll back configuration: {rollback_error}")
                }
            };
            return Err(FlowError::git(format!("create branch '{name}'"), error));
        }
        println!("✓ Created branch '{name}'");
    }
    println!("✓ Added base branch: {name}");
    Ok(())
}

fn add_topic(matches: &ArgMatches) -> Result<(), FlowError> {
    let name = positional(matches, "name");
    let parent_name = positional(matches, "parent");
    let prefix = matches
        .get_one::<String>("prefix")
        .map_or("", String::as_str);
    let starting_point = matches
        .get_one::<String>("starting-point")
        .map_or("", String::as_str);
    let upstream = matches
        .get_one::<String>("upstream-strategy")
        .map_or("", String::as_str);
    let downstream = matches
        .get_one::<String>("downstream-strategy")
        .map_or("", String::as_str);
    let tag = matches.get_one::<bool>("tag").copied().unwrap_or(false);
    let shared = matches.get_flag("shared");
    let (directory, repo, mut config) = load_config_for_edit(shared)?;

    validate_branch_name(&directory, name)?;
    if let Some(canonical) = config.resolve_branch_name(name) {
        return Err(FlowError::BranchExists(canonical.to_owned()));
    }
    let parent = config
        .resolve_branch_name(parent_name)
        .ok_or_else(|| FlowError::BranchNotFound(parent_name.to_owned()))?
        .to_owned();
    let starting_point = if starting_point.is_empty() {
        parent.clone()
    } else {
        config
            .resolve_branch_name(starting_point)
            .ok_or_else(|| FlowError::BranchNotFound(starting_point.to_owned()))?
            .to_owned()
    };
    let prefix = if prefix.is_empty() {
        format!("{name}/")
    } else {
        prefix.to_owned()
    };
    let upstream = default_strategy(upstream);
    let downstream = default_strategy(downstream);
    validate_strategy(upstream)?;
    validate_strategy(downstream)?;

    config.branches.insert(
        name.to_owned(),
        BranchConfig {
            branch_type: "topic".to_owned(),
            parent,
            start_point: starting_point,
            upstream_strategy: upstream.to_owned(),
            downstream_strategy: downstream.to_owned(),
            prefix,
            tag,
            ..BranchConfig::default()
        },
    );
    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Added topic branch type: {name}");
    Ok(())
}

fn positional<'a>(matches: &'a ArgMatches, name: &str) -> &'a str {
    matches.get_one::<String>(name).map_or("", String::as_str)
}

fn default_strategy(strategy: &str) -> &str {
    if strategy.is_empty() {
        "merge"
    } else {
        strategy
    }
}

fn has_cycle(config: &Config, name: &str, parent: &str) -> bool {
    let mut visited = std::collections::BTreeSet::new();
    let mut current = parent;
    while !current.is_empty() {
        if current == name || !visited.insert(current.to_owned()) {
            return true;
        }
        let Some(branch) = config.branches.get(current) else {
            break;
        };
        current = &branch.parent;
    }
    false
}
