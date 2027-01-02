use std::{env, path::PathBuf};
mod options;
mod starter;

use crate::{
    config::{self, Config},
    coordination::notice,
    errors::FlowError,
    git::{self, ConfigScope, Repo},
    hooks::{self, HookAction, HookContext},
    note_anchors, note_reminders, worktree,
};
use clap::{Arg, ArgAction, ArgMatches, Command};

use self::options::{note_template, resolve_worktree_overrides};

pub(in crate::cmd) fn command(branch_type: &str) -> Command {
    Command::new("start")
        .about(format!("Start a new {branch_type} branch"))
        .arg(Arg::new("name").index(1).value_name("NAME").help("Name of the new branch"))
        .arg(Arg::new("base").index(2).value_name("BASE").help("Branch, tag, or commit to start from"))
        .arg(
            Arg::new("fetch")
                .long("fetch")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-fetch")
                .help("Fetch from the configured remote before starting"),
        )
        .arg(Arg::new("no-fetch").long("no-fetch").action(ArgAction::SetTrue).help("Do not fetch before starting"))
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
        .arg(
            Arg::new("clipboard")
                .long("clipboard")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-clipboard")
                .help("Copy the starter prompt to the clipboard, even in a non-interactive run"),
        )
        .arg(
            Arg::new("no-clipboard")
                .long("no-clipboard")
                .action(ArgAction::SetTrue)
                .help("Do not copy the starter prompt to the clipboard"),
        )
        .arg(
            Arg::new("worktree")
                .short('w')
                .long("worktree")
                .action(ArgAction::Append)
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value("true")
                .value_parser(clap::value_parser!(bool))
                .help("Create a worktree for the new branch"),
        )
        .arg(
            Arg::new("no-worktree")
                .long("no-worktree")
                .action(ArgAction::Append)
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value("true")
                .value_parser(clap::value_parser!(bool))
                .help("Do not create a worktree, even if the branch type defaults to one"),
        )
        .arg(
            Arg::new("worktree-path")
                .long("worktree-path")
                .action(ArgAction::Append)
                .value_name("PATH")
                .help("Create the worktree at this path (implies --worktree)"),
        )
}

pub(in crate::cmd) struct StartRequest {
    pub name: String,
    pub base: Option<String>,
    pub fetch: Option<bool>,
    pub note: Option<bool>,
    pub worktree: Option<bool>,
    pub worktree_path: String,
}

pub(in crate::cmd) struct StartedBranch {
    pub short_name: String,
    pub full_branch_name: String,
    pub worktree: Option<PathBuf>,
}

pub(in crate::cmd) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let (worktree, worktree_path) = resolve_worktree_overrides(matches);
    let request = StartRequest {
        name: matches.get_one::<String>("name").cloned().unwrap_or_default(),
        base: matches.get_one::<String>("base").cloned(),
        fetch: if matches.get_flag("fetch") {
            Some(true)
        } else if matches.get_flag("no-fetch") {
            Some(false)
        } else {
            None
        },
        note: if matches.get_flag("no-note") { Some(false) } else { matches.get_one::<bool>("note").copied() },
        worktree,
        worktree_path,
    };
    let clipboard = if matches.get_flag("clipboard") {
        Some(true)
    } else if matches.get_flag("no-clipboard") {
        Some(false)
    } else {
        None
    };
    // Direct starts announce the handoff; `release ship` reuses the workflow without a starter prompt.
    let started = run_with_request(branch_type, request)?;
    starter::announce(&started.full_branch_name, started.worktree.as_deref(), clipboard);
    Ok(())
}

pub(in crate::cmd) fn run_with_request(branch_type: &str, request: StartRequest) -> Result<StartedBranch, FlowError> {
    let directory =
        env::current_dir().map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    let initialized = config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?;
    if !initialized {
        return Err(FlowError::NotInitialized);
    }

    let requested_name = request.name.as_str();
    let name = hooks::run_version_filter(&repo, branch_type, requested_name)?;
    if name != requested_name {
        if requested_name.is_empty() {
            println!("Version filter derived name '{name}'");
        } else {
            println!("Version filter changed '{requested_name}' to '{name}'");
        }
    }
    if name.is_empty() {
        return Err(FlowError::InvalidInput("branch name cannot be empty".to_owned()));
    }

    let config = config::load_config(&directory).map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .topic_branch(branch_type)
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let mut create_note = config.notes_enabled();
    if let Some(note) = branch_config.note {
        create_note = note;
    } else if branch_type.eq_ignore_ascii_case("fix") || branch_type.eq_ignore_ascii_case("release") {
        create_note = false;
    }
    if let Some(note) = request.note {
        create_note = note;
    }
    let note_template = if create_note { note_template(&repo)? } else { None };

    let full_branch_name = branch_config.full_name(&name);
    let create_worktree = request.worktree.unwrap_or(branch_config.worktree);
    let worktree_path = request.worktree_path;
    if create_worktree {
        if !repo.has_commits().map_err(|error| FlowError::git("check for commits", error))? {
            return Err(FlowError::InvalidInput(
                "cannot create a worktree in a repository with no commits; commit first, then start the branch"
                    .to_owned(),
            ));
        }
        let target = worktree::resolve_target(&directory, &config, &repo, &full_branch_name, &worktree_path)
            .map_err(|error| FlowError::git("compute worktree path", error))?;
        if worktree::target_is_occupied(&target).map_err(|error| FlowError::git("inspect target path", error))? {
            return Err(FlowError::WorktreePathOccupied(target.display().to_string()));
        }
    }

    let configured_start_point =
        if branch_config.start_point.is_empty() { &branch_config.parent } else { &branch_config.start_point };
    let start_point =
        request.base.as_deref().filter(|base| !base.is_empty()).map_or(configured_start_point.as_str(), |base| base);

    let hook_context = HookContext {
        branch_type: branch_type.to_owned(),
        branch_name: name.clone(),
        full_branch: full_branch_name.clone(),
        base_branch: start_point.to_owned(),
        origin: config.remote.clone(),
        version: if branch_config.tag { name.clone() } else { String::new() },
    };
    let started = hooks::with_hooks(&repo, HookAction::Start, &hook_context, || {
        let mut created_worktree = None;
        let should_fetch = resolve_fetch(&config, branch_type, request.fetch);
        if should_fetch
            && repo.remote_exists(&config.remote).map_err(|error| FlowError::git("check configured remote", error))?
        {
            println!("Fetching remote branches from '{}'...", config.remote);
            if let Err(error) = repo.fetch(&config.remote) {
                eprintln!("Warning: could not fetch remote branches from '{}': {error}", config.remote);
            }
        }

        if repo.branch_exists(&full_branch_name).map_err(|error| FlowError::git("check branch", error))? {
            return Err(FlowError::BranchExists(full_branch_name.clone()));
        }
        if !repo.ref_exists(start_point).map_err(|error| FlowError::git("check start point", error))? {
            return Err(FlowError::BranchNotFound(start_point.to_owned()));
        }

        if create_worktree {
            repo.create_branch_without_checkout(&full_branch_name, start_point)
                .map_err(|error| FlowError::git("create branch", error))?;
        } else {
            repo.create_branch(&full_branch_name, start_point)
                .map_err(|error| FlowError::git("create branch", error))?;
        }
        let key = git::base_branch_key(&full_branch_name);
        if let Err(error) = git::write_config(&directory, &key, start_point, &ConfigScope::Default) {
            eprintln!("Warning: Failed to store base branch: {error}");
        }
        println!("Created branch '{full_branch_name}' from '{start_point}'.");
        let mut reminder = None;
        if create_worktree {
            let target = worktree::create_at(&directory, &config, &repo, &full_branch_name, &worktree_path, false)?;
            if create_note {
                let worktree_repo = Repo::open(&target).map_err(|error| FlowError::git("open new worktree", error))?;
                let anchor = worktree_repo
                    .create_note_anchor(&full_branch_name, note_template.as_deref())
                    .map_err(|error| FlowError::git("create note anchor", error))?;
                if let Err(error) = note_anchors::record(&worktree_repo, &full_branch_name, &anchor) {
                    eprintln!("Warning: Failed to record note anchor for '{full_branch_name}': {error}");
                }
                reminder = Some(note_reminders::start_reminder(&full_branch_name, &anchor));
            }
            println!("Created worktree for branch '{full_branch_name}' at {}", target.display());
            created_worktree = Some(target);
        } else if create_note {
            let anchor = repo
                .create_note_anchor(&full_branch_name, note_template.as_deref())
                .map_err(|error| FlowError::git("create note anchor", error))?;
            if let Err(error) = note_anchors::record(&repo, &full_branch_name, &anchor) {
                eprintln!("Warning: Failed to record note anchor for '{full_branch_name}': {error}");
            }
            reminder = Some(note_reminders::start_reminder(&full_branch_name, &anchor));
        }
        if let Some(reminder) = reminder {
            println!("{reminder}");
        }
        Ok(StartedBranch {
            short_name: name.clone(),
            full_branch_name: full_branch_name.clone(),
            worktree: created_worktree,
        })
    })?;
    notice::after_start(&repo);
    Ok(started)
}

fn resolve_fetch(config: &Config, branch_type: &str, requested: Option<bool>) -> bool {
    if let Some(fetch) = requested {
        return fetch;
    }
    let key = format!("gitflow.{branch_type}.start.fetch");
    config.command_config.get(&key).is_none_or(|value| config::parse_bool(value))
}
