use clap::{Arg, ArgMatches, Command};

use crate::{config::Config, errors::FlowError};

use super::common::{
    bool_arg, load_config_for_edit, persist_config, shared_arg, strategy_arg, validate_strategy,
};

pub(super) fn command() -> Command {
    Command::new("edit")
        .about("Edit base branch or topic branch type configuration")
        .subcommand(
            Command::new("base")
                .about("Edit a base branch configuration")
                .arg(Arg::new("name").required(true))
                .arg(strategy_arg("upstream-strategy"))
                .arg(strategy_arg("downstream-strategy"))
                .arg(bool_arg("auto-update", "Auto-update from parent on finish"))
                .arg(shared_arg()),
        )
        .subcommand(
            Command::new("topic")
                .about("Edit a topic branch type configuration")
                .arg(Arg::new("name").required(true))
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
        Some(("base", arguments)) => edit_base(arguments),
        Some(("topic", arguments)) => edit_topic(arguments),
        None => {
            let mut command = command();
            command
                .print_help()
                .map_err(|error| FlowError::git("print config edit help", error.to_string()))?;
            println!();
            Ok(())
        }
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered config edit type: {name}"
        ))),
    }
}

fn edit_base(matches: &ArgMatches) -> Result<(), FlowError> {
    let name = value(matches, "name");
    let upstream = value(matches, "upstream-strategy");
    let downstream = value(matches, "downstream-strategy");
    let auto_update = matches.get_one::<bool>("auto-update").copied();
    let shared = matches.get_flag("shared");
    let (directory, repo, mut config) = load_config_for_edit(shared)?;
    let canonical_name = canonical_branch_name(&config, name)?;
    let branch = config
        .branches
        .get_mut(&canonical_name)
        .expect("resolved branch is present in the configuration");
    if branch.branch_type != "base" {
        return Err(FlowError::InvalidInput(format!(
            "unknown branch type: {}",
            branch.branch_type
        )));
    }
    if !upstream.is_empty() {
        validate_strategy(upstream)?;
        branch.upstream_strategy = upstream.to_owned();
    }
    if !downstream.is_empty() {
        validate_strategy(downstream)?;
        branch.downstream_strategy = downstream.to_owned();
    }
    if let Some(auto_update) = auto_update {
        branch.auto_update = auto_update;
    }

    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Updated base branch: {canonical_name}");
    Ok(())
}

fn edit_topic(matches: &ArgMatches) -> Result<(), FlowError> {
    let name = value(matches, "name");
    let prefix = value(matches, "prefix");
    let starting_point = value(matches, "starting-point");
    let upstream = value(matches, "upstream-strategy");
    let downstream = value(matches, "downstream-strategy");
    let tag = matches.get_one::<bool>("tag").copied();
    let shared = matches.get_flag("shared");
    let (directory, repo, mut config) = load_config_for_edit(shared)?;
    let canonical_name = canonical_branch_name(&config, name)?;
    let canonical_starting_point = if starting_point.is_empty() {
        None
    } else {
        Some(canonical_branch_name(&config, starting_point)?)
    };
    let branch = config
        .branches
        .get_mut(&canonical_name)
        .expect("resolved branch is present in the configuration");
    if branch.branch_type != "topic" {
        return Err(FlowError::InvalidInput(format!(
            "unknown branch type: {}",
            branch.branch_type
        )));
    }
    if !prefix.is_empty() {
        branch.prefix = prefix.to_owned();
    }
    if let Some(starting_point) = canonical_starting_point {
        branch.start_point = starting_point;
    }
    if !upstream.is_empty() {
        validate_strategy(upstream)?;
        branch.upstream_strategy = upstream.to_owned();
    }
    if !downstream.is_empty() {
        validate_strategy(downstream)?;
        branch.downstream_strategy = downstream.to_owned();
    }
    if let Some(tag) = tag {
        branch.tag = tag;
    }

    persist_config(&directory, &repo, &config, shared)
        .map_err(|error| FlowError::git("save configuration", error))?;
    println!("✓ Updated topic branch type: {canonical_name}");
    Ok(())
}

fn canonical_branch_name(config: &Config, name: &str) -> Result<String, FlowError> {
    config
        .resolve_branch_name(name)
        .map(str::to_owned)
        .ok_or_else(|| FlowError::BranchNotFound(name.to_owned()))
}

fn value<'a>(matches: &'a ArgMatches, name: &str) -> &'a str {
    matches.get_one::<String>(name).map_or("", String::as_str)
}
