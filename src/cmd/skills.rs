use std::env;
use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    errors::FlowError,
    git::Repo,
    skills::{self, Target},
};

const ABOUT: &str = "Install and inspect the bundled agent skills";
const LONG_ABOUT: &str = "Install the agent skills that describe this git-flow workflow \
    for AI agent harnesses. Run 'git flow skills list' to see what is bundled.\n\n\
    By default skills are installed globally to ~/.agents/skills; --local installs them \
    to .agents/skills at the current worktree root instead, where a repository can commit \
    and share them. 'git flow init' installs them automatically unless --no-skills is given.";

const LOCAL_HELP: &str = "Install into .agents/skills at the current worktree root instead of ~/.agents/skills";

pub(super) fn command() -> Command {
    Command::new("skills")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .subcommand(
            Command::new("add")
                .about("Install bundled agent skills")
                .long_about(
                    "Install bundled agent skills as <directory>/<skill>/SKILL.md.\n\n\
                     An existing entry is never touched unless --force is given; --force replaces \
                     the whole entry (a symlink, file, or directory) with a fresh copy of the \
                     bundled skill. Entries whose content already matches the bundle are skipped.",
                )
                .arg(
                    Arg::new("names")
                        .value_name("SKILL")
                        .num_args(0..)
                        .help("Skill to install (repeatable; defaults to all bundled skills)"),
                )
                .arg(Arg::new("local").long("local").action(ArgAction::SetTrue).help(LOCAL_HELP))
                .arg(
                    Arg::new("force")
                        .long("force")
                        .short('f')
                        .action(ArgAction::SetTrue)
                        .help("Replace existing skill entries, removing their contents"),
                ),
        )
        .subcommand(
            Command::new("list")
                .about("List bundled agent skills and their installed status")
                .arg(Arg::new("local").long("local").action(ArgAction::SetTrue).help(LOCAL_HELP)),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let directory =
        env::current_dir().map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    match matches.subcommand() {
        Some(("add", arguments)) => add(&directory, arguments),
        Some(("list", arguments)) => list(&directory, arguments),
        None => print_help(),
        Some((name, _)) => Err(FlowError::InvalidInput(format!("unregistered skills command: {name}"))),
    }
}

fn add(directory: &Path, matches: &ArgMatches) -> Result<(), FlowError> {
    let requested: Vec<String> = match matches.get_many::<String>("names") {
        Some(values) => values.cloned().collect(),
        None => skills::names(),
    };
    for name in &requested {
        if skills::find(name).is_none() {
            return Err(FlowError::InvalidInput(format!(
                "unknown skill '{name}'; available: {}",
                skills::names().join(", ")
            )));
        }
    }

    let repo = local_repo(directory, matches)?;
    let target_directory = skills::target_directory(target(matches), repo.as_ref())?;
    let force = matches.get_flag("force");
    let outcomes = skills::install(&target_directory, &requested, force)?;
    print!("{}", skills::install_report(&outcomes, &target_directory));
    Ok(())
}

fn list(directory: &Path, matches: &ArgMatches) -> Result<(), FlowError> {
    let repo = local_repo(directory, matches)?;
    let target_directory = skills::target_directory(target(matches), repo.as_ref())?;
    let statuses = skills::statuses(&target_directory)?;
    print!("{}", skills::list_report(&statuses, &target_directory));
    Ok(())
}

fn target(matches: &ArgMatches) -> Target {
    if matches.get_flag("local") { Target::Local } else { Target::Global }
}

/// The repository is only needed to resolve the local target directory.
fn local_repo(directory: &Path, matches: &ArgMatches) -> Result<Option<Repo>, FlowError> {
    if !matches.get_flag("local") {
        return Ok(None);
    }
    Repo::open(directory).map(Some).map_err(|_| FlowError::NotRepository)
}

fn print_help() -> Result<(), FlowError> {
    let mut command = command();
    command.print_help().map_err(|error| FlowError::git("print skills help", error.to_string()))?;
    println!();
    Ok(())
}
