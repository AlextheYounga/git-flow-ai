use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{config, errors::FlowError, git::Repo};

pub(super) fn command(branch_type: &str) -> Command {
    Command::new("checkout")
        .about(format!("Check out a {branch_type} branch"))
        .arg(
            Arg::new("name")
                .index(1)
                .value_name("NAME")
                .help("Branch name or unique name prefix"),
        )
        .arg(
            Arg::new("showcommands")
                .long("showcommands")
                .action(ArgAction::SetTrue)
                .help("Print the Git command before running it"),
        )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;

    let name = matches.get_one::<String>("name").map_or("", String::as_str);
    if name.is_empty() {
        return list_branches(&repo, branch_type, &branch_config.prefix);
    }

    let mut branch = format!("{}{name}", branch_config.prefix);
    if !repo
        .branch_exists(&branch)
        .map_err(|error| FlowError::git("check branch", error))?
    {
        let prefix = format!("{}{name}", branch_config.prefix);
        let branches = repo
            .local_branches()
            .map_err(|error| FlowError::git("list branches", error))?;
        let matches: Vec<_> = branches
            .into_iter()
            .filter(|candidate| candidate.starts_with(&prefix))
            .collect();

        match matches.as_slice() {
            [] => return Err(FlowError::BranchNotFound(branch)),
            [match_branch] => branch.clone_from(match_branch),
            _ => {
                return Err(FlowError::git(
                    "checkout branch",
                    format!(
                        "ambiguous branch name '{name}' matches multiple branches:\n  {}",
                        matches.join("\n  ")
                    ),
                ));
            }
        }
    }

    if matches.get_flag("showcommands") {
        println!("$ git checkout {branch}");
    }
    repo.checkout(&branch)
        .map_err(|error| FlowError::git(format!("checkout branch '{branch}'"), error))?;
    println!("Switched to branch '{branch}'");
    Ok(())
}

fn list_branches(repo: &Repo, branch_type: &str, prefix: &str) -> Result<(), FlowError> {
    let branches = repo
        .local_branches()
        .map_err(|error| FlowError::git("list branches", error))?;
    let matching: Vec<_> = branches
        .iter()
        .filter(|branch| branch.starts_with(prefix))
        .collect();

    println!("Available {branch_type} branches:");
    if matching.is_empty() {
        println!("No {branch_type} branches exist.");
    } else {
        for branch in matching {
            println!("  {}", branch.strip_prefix(prefix).unwrap_or(branch));
        }
    }
    Ok(())
}
