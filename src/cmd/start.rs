use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::{self, ConfigScope, Repo},
    hooks::{self, HookAction, HookContext},
};

pub(super) fn command(branch_type: &str) -> Command {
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
        )
        .arg(
            Arg::new("note")
                .long("note")
                .action(ArgAction::Set)
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value("true")
                .value_parser(clap::value_parser!(bool))
                .conflicts_with("no-note")
                .help("Create a note anchor for the new branch"),
        )
        .arg(
            Arg::new("no-note")
                .long("no-note")
                .action(ArgAction::SetTrue)
                .help("Do not create a note anchor, overriding configured defaults"),
        )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    let initialized = config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?;
    if !initialized {
        return Err(FlowError::NotInitialized);
    }

    let requested_name = matches.get_one::<String>("name").map_or("", String::as_str);
    let name = hooks::run_version_filter(&repo, branch_type, requested_name)?;
    if name != requested_name {
        if requested_name.is_empty() {
            println!("Version filter derived name '{name}'");
        } else {
            println!("Version filter changed '{requested_name}' to '{name}'");
        }
    }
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
    let mut create_note = config
        .command_config
        .get("gitflow.notes.enabled")
        .is_some_and(|value| config::parse_bool(value));
    if let Some(note) = branch_config.note {
        create_note = note;
    }
    if matches.get_flag("no-note") {
        create_note = false;
    }
    if let Some(note) = matches.get_one::<bool>("note") {
        create_note = *note;
    }
    let note_template = if create_note {
        note_template(&repo)?
    } else {
        None
    };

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

    let hook_context = HookContext {
        branch_type: branch_type.to_owned(),
        branch_name: name.clone(),
        full_branch: full_branch_name.clone(),
        base_branch: start_point.to_owned(),
        origin: config.remote.clone(),
        version: if branch_config.tag {
            name.clone()
        } else {
            String::new()
        },
    };
    hooks::with_hooks(&repo, HookAction::Start, hook_context, || {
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
        let key = git::base_branch_key(&full_branch_name);
        if let Err(error) = git::write_config(&directory, &key, start_point, &ConfigScope::Default)
        {
            eprintln!("Warning: Failed to store base branch: {error}");
        }
        println!("Created branch '{full_branch_name}' from '{start_point}'");
        if create_note {
            repo.create_note_anchor(&full_branch_name, note_template.as_deref())
                .map_err(|error| FlowError::git("create note anchor", error))?;
        }
        Ok(())
    })
}

fn note_template(repo: &Repo) -> Result<Option<std::path::PathBuf>, FlowError> {
    let configured = git::read_config(
        repo.work_tree(),
        "gitflow.notes.template",
        &ConfigScope::Default,
    )
    .map_err(|error| FlowError::git("read note template configuration", error))?;
    let explicit = configured.as_ref().is_some_and(|path| !path.is_empty());
    let path = if let Some(path) = configured.filter(|path| !path.is_empty()) {
        let path = std::path::PathBuf::from(path);
        if path.is_absolute() {
            path
        } else {
            repo.work_tree().join(path)
        }
    } else {
        repo.common_git_dir()
            .map_err(|error| FlowError::git("locate Git common directory", error))?
            .join("gitflow")
            .join("notes-template")
    };

    match std::fs::read(&path) {
        Ok(_) => Ok(Some(path)),
        Err(error) if !explicit && error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(FlowError::git(
            "read note template",
            format!("{}: {error}", path.display()),
        )),
    }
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
