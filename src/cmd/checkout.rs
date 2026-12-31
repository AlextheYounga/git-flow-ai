use clap::{Arg, ArgAction, ArgMatches, Command};

use std::path::Path;

use crate::{
    config,
    errors::FlowError,
    git::{self, Repo},
    navigate, worktree,
};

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
        .arg(
            Arg::new("worktree")
                .short('w')
                .long("worktree")
                .action(ArgAction::SetTrue)
                .help("Create the branch's worktree if it does not exist, then navigate to it"),
        )
        .arg(
            Arg::new("force")
                .long("force")
                .action(ArgAction::SetTrue)
                .help("Remove a plain directory in the way of a new worktree"),
        )
        .arg(
            Arg::new("no-cd")
                .long("no-cd")
                .action(ArgAction::SetTrue)
                .help("Do not write a navigation destination for the calling shell"),
        )
        .arg(
            Arg::new("quiet")
                .short('q')
                .long("quiet")
                .action(ArgAction::SetTrue)
                .help("Do not print the shell-init tip"),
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

    let existing = repo
        .worktree_for_branch(&branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?;
    if let Some(existing) = existing {
        let present = worktree::is_present(&existing.path)
            .map_err(|error| FlowError::git("inspect the worktree directory", error))?;
        if !present {
            return Err(FlowError::git(
                format!("check out branch '{branch}'"),
                format!(
                    "its worktree at {} is gone; 'git flow worktree prune' drops stale entries",
                    existing.path.display()
                ),
            ));
        }
        if !git::same_path(&existing.path, repo.work_tree()) {
            return navigate_to_worktree(
                &branch,
                &existing.path,
                false,
                matches.get_flag("no-cd"),
                matches.get_flag("quiet"),
            );
        }
    } else if matches.get_flag("worktree") {
        let path = worktree::resolve_target(&directory, &config, &repo, &branch, "")
            .map_err(|error| FlowError::git("compute worktree path", error))?;
        if worktree::target_is_occupied(&path)
            .map_err(|error| FlowError::git("inspect target path", error))?
            && !matches.get_flag("force")
        {
            return Err(FlowError::WorktreePathOccupied(path.display().to_string()));
        }
        let path = worktree::create_at(
            &directory,
            &config,
            &repo,
            &branch,
            "",
            matches.get_flag("force"),
        )?;
        return navigate_to_worktree(
            &branch,
            &path,
            true,
            matches.get_flag("no-cd"),
            matches.get_flag("quiet"),
        );
    }

    if matches.get_flag("showcommands") {
        println!("$ git checkout {branch}");
    }
    repo.checkout(&branch)
        .map_err(|error| FlowError::git(format!("checkout branch '{branch}'"), error))?;
    println!("Switched to branch '{branch}'");
    Ok(())
}

fn navigate_to_worktree(
    branch: &str,
    path: &Path,
    created: bool,
    no_cd: bool,
    quiet: bool,
) -> Result<(), FlowError> {
    if created {
        println!(
            "Created worktree for branch '{branch}' at {}",
            path.display()
        );
    } else {
        println!("Worktree for branch '{branch}' at {}", path.display());
    }
    println!("To switch to it: cd {}", path.display());
    navigate::shell_init_tip(quiet);
    if !no_cd && let Err(error) = navigate::write_destination(path) {
        eprintln!("Warning: {error}");
    }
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
