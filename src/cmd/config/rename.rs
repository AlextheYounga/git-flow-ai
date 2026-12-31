use clap::{Arg, ArgMatches, Command};

use crate::{config::Config, errors::FlowError};

use super::common::{
    canonical_branch_name, load_config_for_edit, persist_config, remove_branch_section, shared_arg,
    validate_branch_name,
};

pub(super) fn command() -> Command {
    Command::new("rename")
        .about("Rename a base branch or topic branch type")
        .subcommand(
            Command::new("base")
                .about("Rename a base branch configuration and Git branch")
                .arg(Arg::new("old-name").required(true))
                .arg(Arg::new("new-name").required(true))
                .arg(shared_arg()),
        )
        .subcommand(
            Command::new("topic")
                .about("Rename a topic branch type configuration")
                .arg(Arg::new("old-name").required(true))
                .arg(Arg::new("new-name").required(true))
                .arg(shared_arg()),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    match matches.subcommand() {
        Some(("base", arguments)) => rename_base(arguments),
        Some(("topic", arguments)) => rename_topic(arguments),
        None => {
            let mut command = command();
            command
                .print_help()
                .map_err(|error| FlowError::git("print config rename help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered config rename type: {name}"
        ))),
    }
}

fn rename_base(matches: &ArgMatches) -> Result<(), FlowError> {
    let old_name = value(matches, "old-name");
    let new_name = value(matches, "new-name");
    let shared = matches.get_flag("shared");
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    validate_branch_name(&directory, new_name)?;
    let (directory, repo, mut config) = load_config_for_edit(shared)?;
    let old_name = canonical_branch_name(&config, old_name)?;
    let branch = config
        .branches
        .get(&old_name)
        .expect("resolved branch is present in the configuration")
        .clone();
    ensure_type(&branch.branch_type, "base")?;
    ensure_name_available(&config, &old_name, new_name)?;

    if repo
        .branch_exists(&old_name)
        .map_err(|error| FlowError::git("check if Git branch exists", error))?
    {
        let case_only_rename = old_name != new_name && old_name.eq_ignore_ascii_case(new_name);
        let rename = repo.rename_branch(&old_name, new_name);
        let rename = if rename.is_err() && case_only_rename {
            repo.rename_branch_force(&old_name, new_name)
        } else {
            rename
        };
        rename.map_err(|error| {
            FlowError::git(format!("rename branch '{old_name}' to '{new_name}'"), error)
        })?;
        println!("✓ Renamed Git branch: {old_name} → {new_name}");
    }

    remove_branch_section(&directory, &repo, &old_name, shared).map_err(|error| {
        FlowError::git(format!("remove old branch config for '{old_name}'"), error)
    })?;
    config.branches.remove(&old_name);
    config.branches.insert(new_name.to_owned(), branch);
    update_references(&mut config, &old_name, new_name);
    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Renamed base branch: {old_name} → {new_name}");
    Ok(())
}

fn rename_topic(matches: &ArgMatches) -> Result<(), FlowError> {
    let old_name = value(matches, "old-name");
    let new_name = value(matches, "new-name");
    let shared = matches.get_flag("shared");
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    validate_branch_name(&directory, new_name)?;
    let (directory, repo, mut config) = load_config_for_edit(shared)?;
    let old_name = canonical_branch_name(&config, old_name)?;
    let branch = config
        .branches
        .get(&old_name)
        .expect("resolved branch is present in the configuration")
        .clone();
    ensure_type(&branch.branch_type, "topic")?;
    ensure_name_available(&config, &old_name, new_name)?;

    remove_branch_section(&directory, &repo, &old_name, shared).map_err(|error| {
        FlowError::git(format!("remove old branch config for '{old_name}'"), error)
    })?;
    config.branches.remove(&old_name);
    config.branches.insert(new_name.to_owned(), branch);
    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Renamed topic branch type: {old_name} → {new_name}");
    Ok(())
}

fn ensure_type(actual: &str, expected: &str) -> Result<(), FlowError> {
    if actual == expected {
        Ok(())
    } else {
        Err(FlowError::InvalidInput(format!(
            "unknown branch type: {actual}"
        )))
    }
}

fn ensure_name_available(config: &Config, old_name: &str, new_name: &str) -> Result<(), FlowError> {
    if let Some(existing_name) = config.resolve_branch_name(new_name)
        && existing_name != old_name
    {
        return Err(FlowError::BranchExists(existing_name.to_owned()));
    }
    Ok(())
}

fn update_references(config: &mut Config, old_name: &str, new_name: &str) {
    for branch in config.branches.values_mut() {
        if branch.parent.eq_ignore_ascii_case(old_name) {
            branch.parent = new_name.to_owned();
        }
        if branch.start_point.eq_ignore_ascii_case(old_name) {
            branch.start_point = new_name.to_owned();
        }
    }
}

fn value<'a>(matches: &'a ArgMatches, name: &str) -> &'a str {
    matches.get_one::<String>(name).map_or("", String::as_str)
}
