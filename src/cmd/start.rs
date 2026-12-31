use std::collections::BTreeSet;

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

pub(super) fn commands() -> Vec<Command> {
    let mut branch_types = BTreeSet::new();
    if let Ok(directory) = std::env::current_dir()
        && let Ok(repo) = git::Repo::open(&directory)
    {
        let config = config::load_config(&directory).unwrap_or_else(|_| config::default_config());
        branch_types.extend(topic_types(&config));

        let shared_path = repo.work_tree().join(".gitflow");
        if shared_path.is_file()
            && let Ok(shared) = config::load_shared(&directory, &shared_path)
        {
            branch_types.extend(topic_types(&shared));
        }
    }
    if branch_types.is_empty() {
        branch_types = topic_types(&config::default_config());
    }

    branch_types.into_iter().map(branch_command).collect()
}

fn topic_types(config: &Config) -> BTreeSet<String> {
    config
        .branches
        .iter()
        .filter(|(_, branch)| branch.branch_type == "topic")
        .map(|(name, _)| name.clone())
        .collect()
}

fn branch_command(branch_type: String) -> Command {
    Command::new(branch_type.clone())
        .about(format!("Manage {branch_type} branches"))
        .subcommand(
            Command::new("start")
                .about(format!("Start a new {branch_type} branch"))
                .arg(
                    Arg::new("name")
                        .index(1)
                        .value_name("NAME")
                        .help("Name of the new branch"),
                )
                .arg(
                    Arg::new("base")
                        .index(2)
                        .value_name("BASE")
                        .help("Branch, tag, or commit to start from"),
                )
                .arg(
                    Arg::new("fetch")
                        .long("fetch")
                        .action(ArgAction::SetTrue)
                        .conflicts_with("no-fetch")
                        .help("Fetch from the configured remote before starting"),
                )
                .arg(
                    Arg::new("no-fetch")
                        .long("no-fetch")
                        .action(ArgAction::SetTrue)
                        .help("Do not fetch before starting"),
                ),
        )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("start", arguments)) => start(branch_type, arguments),
        None => {
            let mut command = branch_command(branch_type.to_owned());
            command
                .print_help()
                .map_err(|error| FlowError::git("print branch help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered branch command: {name}"
        ))),
    }
}

fn start(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    let initialized = config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?;
    if !initialized {
        return Err(FlowError::NotInitialized);
    }

    let name = matches.get_one::<String>("name").map_or("", String::as_str);
    if name.is_empty() {
        return Err(FlowError::InvalidInput(
            "branch name cannot be empty".to_owned(),
        ));
    }

    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let full_branch_name = format!("{}{name}", branch_config.prefix);
    let configured_start_point = if branch_config.start_point.is_empty() {
        &branch_config.parent
    } else {
        &branch_config.start_point
    };
    let start_point = matches
        .get_one::<String>("base")
        .filter(|base| !base.is_empty())
        .map_or(configured_start_point.as_str(), String::as_str);

    let should_fetch = resolve_fetch(&config, branch_type, matches);
    if should_fetch
        && repo
            .remote_exists(&config.remote)
            .map_err(|error| FlowError::git("check configured remote", error))?
    {
        println!("Fetching from {}...", config.remote);
        if let Err(error) = repo.fetch(&config.remote) {
            eprintln!("Warning: {error}");
        }
    }

    if repo
        .branch_exists(&full_branch_name)
        .map_err(|error| FlowError::git("check branch", error))?
    {
        return Err(FlowError::BranchExists(full_branch_name));
    }
    if !repo
        .ref_exists(start_point)
        .map_err(|error| FlowError::git("check start point", error))?
    {
        return Err(FlowError::BranchNotFound(start_point.to_owned()));
    }

    repo.create_branch(&full_branch_name, start_point)
        .map_err(|error| FlowError::git("create branch", error))?;
    let key = format!("gitflow.branch.{full_branch_name}.base");
    if let Err(error) = git::write_config(&directory, &key, start_point, &ConfigScope::Default) {
        eprintln!("Warning: Failed to store base branch: {error}");
    }
    println!("Created branch '{full_branch_name}' from '{start_point}'");
    Ok(())
}

fn resolve_fetch(config: &Config, branch_type: &str, matches: &ArgMatches) -> bool {
    let key = format!("gitflow.{branch_type}.start.fetch");
    let configured = config
        .command_config
        .get(&key)
        .is_none_or(|value| config::parse_bool(value));
    if matches.get_flag("fetch") {
        true
    } else if matches.get_flag("no-fetch") {
        false
    } else {
        configured
    }
}
