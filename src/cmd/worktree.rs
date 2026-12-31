use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    config,
    errors::FlowError,
    git::{self, Repo},
    navigate, worktree as worktree_paths,
};

pub(super) fn command() -> Command {
    Command::new("worktree")
        .about("Manage worktrees for branches")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("add")
                .about("Create a worktree for an existing branch")
                .arg(Arg::new("branch").required(true).value_name("BRANCH"))
                .arg(
                    Arg::new("path")
                        .long("path")
                        .value_name("PATH")
                        .help("Create the worktree at this path instead of the computed one"),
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
                ),
        )
        .subcommand(
            Command::new("remove")
                .about("Remove a worktree for a branch, optionally deleting the branch")
                .arg(Arg::new("branch").required(true).value_name("BRANCH"))
                .arg(
                    Arg::new("all")
                        .long("all")
                        .action(ArgAction::SetTrue)
                        .help("Delete the branch as well as its worktree"),
                )
                .arg(
                    Arg::new("force")
                        .long("force")
                        .action(ArgAction::SetTrue)
                        .help(
                            "Remove even with uncommitted or untracked changes, and with --all delete an unmerged branch too",
                        ),
                )
                .arg(
                    Arg::new("no-cd")
                        .long("no-cd")
                        .action(ArgAction::SetTrue)
                        .help("Do not write a navigation destination for the calling shell"),
                ),
        )
        .subcommand(Command::new("list").about("List linked worktrees"))
        .subcommand(Command::new("prune").about("Drop stale worktree entries"))
        .subcommand(
            Command::new("path")
                .about("Print the computed worktree path for a branch")
                .arg(Arg::new("branch").required(true).value_name("BRANCH")),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;

    match matches.subcommand() {
        Some(("add", arguments)) => add(&directory, &repo, arguments),
        Some(("remove", arguments)) => remove(&directory, &repo, arguments),
        Some(("list", _)) => list(&directory, &repo),
        Some(("prune", _)) => prune(&directory, &repo),
        Some(("path", arguments)) => path(&directory, &repo, arguments),
        None => Ok(()),
        Some((name, _)) => Err(FlowError::InvalidInput(format!(
            "unregistered worktree command: {name}"
        ))),
    }
}

fn require_initialized(directory: &Path) -> Result<(), FlowError> {
    if !config::is_initialized(directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        return Err(FlowError::NotInitialized);
    }
    Ok(())
}

fn initialized_config(directory: &Path) -> Result<config::Config, FlowError> {
    require_initialized(directory)?;
    config::load_config(directory).map_err(|error| FlowError::git("load configuration", error))
}

fn add(directory: &Path, repo: &Repo, matches: &ArgMatches) -> Result<(), FlowError> {
    let config = initialized_config(directory)?;
    let branch = matches
        .get_one::<String>("branch")
        .expect("required branch argument");
    if !repo
        .branch_exists(branch)
        .map_err(|error| FlowError::git("check branch", error))?
    {
        return Err(FlowError::LocalBranchNotFound(branch.clone()));
    }
    if let Some(existing) = repo
        .worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?
    {
        return Err(if existing.main {
            FlowError::BranchCheckedOutElsewhere {
                branch: branch.clone(),
                path: existing.path.display().to_string(),
            }
        } else {
            FlowError::WorktreeExists {
                branch: branch.clone(),
                path: existing.path.display().to_string(),
            }
        });
    }

    let path = matches.get_one::<String>("path").map_or("", String::as_str);
    let target = worktree_paths::resolve_target(directory, &config, repo, branch, path)
        .map_err(|error| FlowError::git("compute worktree path", error))?;
    if worktree_paths::target_is_occupied(&target)
        .map_err(|error| FlowError::git("inspect target path", error))?
    {
        return Err(FlowError::WorktreePathOccupied(
            target.display().to_string(),
        ));
    }
    let target = worktree_paths::create_at(directory, &config, repo, branch, path, false)?;

    println!(
        "Created worktree for branch '{branch}' at {}",
        target.display()
    );
    println!("To switch to it: cd {}", target.display());
    navigate::shell_init_tip(matches.get_flag("quiet"));
    if !matches.get_flag("no-cd")
        && let Err(error) = navigate::write_destination(&target)
    {
        eprintln!("Warning: {error}");
    }
    Ok(())
}

fn remove(directory: &Path, repo: &Repo, matches: &ArgMatches) -> Result<(), FlowError> {
    require_initialized(directory)?;
    let branch = matches
        .get_one::<String>("branch")
        .expect("required branch argument");
    let entry = repo
        .worktree_for_branch(branch)
        .map_err(|error| FlowError::git("look up worktree for branch", error))?
        .ok_or_else(|| FlowError::WorktreeNotFound(branch.clone()))?;
    if entry.main {
        return Err(FlowError::MainWorktree {
            operation: "remove".to_owned(),
            path: entry.path.display().to_string(),
        });
    }

    let force = matches.get_flag("force");
    let all = matches.get_flag("all");
    let directory_exists = match std::fs::metadata(&entry.path) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(FlowError::git(
                "inspect the worktree directory",
                error.to_string(),
            ));
        }
    };
    if directory_exists && !force {
        let dirty = repo
            .worktree_change_count(&entry.path)
            .map_err(|error| FlowError::git("check worktree for changes", error))?
            > 0;
        if dirty {
            return Err(FlowError::WorktreeDirty {
                branch: branch.clone(),
                path: entry.path.display().to_string(),
                force_flag: "--force".to_owned(),
            });
        }
    }

    let main = repo
        .main_work_tree()
        .map_err(|error| FlowError::git("resolve the main worktree", error))?;
    let operation_repo = if git::same_path(repo.work_tree(), &main) {
        repo.clone()
    } else {
        Repo::open(&main).map_err(|error| FlowError::git("open the main worktree", error))?
    };
    if all && !force {
        operation_repo
            .ensure_branch_merged(branch)
            .map_err(|error| FlowError::git(format!("delete branch '{branch}'"), error))?;
    }

    let stranded = std::env::current_dir()
        .ok()
        .is_some_and(|current| git::is_within(&current, &entry.path));
    let destination_file = if stranded && !matches.get_flag("no-cd") {
        navigate::destination_file()
    } else {
        None
    };

    operation_repo
        .remove_worktree(&entry.path, force)
        .map_err(|error| FlowError::git("remove worktree", error))?;
    if let Err(error) = worktree_paths::clear_marker(&operation_repo, branch) {
        eprintln!("Warning: failed to clear worktree provenance for '{branch}': {error}");
    }
    if let Some(destination_file) = destination_file
        && let Err(error) = navigate::write_destination_to(&destination_file, &main)
    {
        eprintln!("Warning: {error}");
    }
    if all {
        operation_repo
            .delete_branch(branch, force)
            .map_err(|error| FlowError::git(format!("delete branch '{branch}'"), error))?;
        let base_key = git::base_branch_key(branch);
        if let Err(error) = git::unset_config_if_present(operation_repo.work_tree(), &base_key) {
            eprintln!("Warning: failed to clean up base config for '{branch}': {error}");
        }
    }
    let outcome = if all { "branch deleted" } else { "branch kept" };
    println!(
        "Removed worktree for branch '{branch}' at {} ({outcome})",
        entry.path.display()
    );
    Ok(())
}

fn list(directory: &Path, repo: &Repo) -> Result<(), FlowError> {
    require_initialized(directory)?;
    let entries = repo
        .list_worktrees()
        .map_err(|error| FlowError::git("list worktrees", error))?;
    let entries = entries
        .into_iter()
        .filter(|entry| !entry.main)
        .collect::<Vec<_>>();
    if entries.is_empty() {
        println!("No linked worktrees found");
        return Ok(());
    }
    let managed = worktree_paths::managed_branches(repo)
        .map_err(|error| FlowError::git("list worktree provenance markers", error))?;
    let managed = managed
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let rows = entries
        .iter()
        .map(|entry| {
            let branch = if entry.branch.is_empty() {
                "(detached)"
            } else {
                entry.branch.as_str()
            };
            let tag = if entry.branch.is_empty() || !managed.contains(&entry.branch) {
                "  (unmanaged)"
            } else {
                ""
            };
            (branch, entry.path.as_path(), tag)
        })
        .collect::<Vec<_>>();
    let width = rows
        .iter()
        .map(|(branch, _, _)| branch.len())
        .max()
        .unwrap_or_default();
    for (branch, path, tag) in rows {
        println!("{branch:<width$}  {}{tag}", path.display());
    }
    Ok(())
}

fn prune(directory: &Path, repo: &Repo) -> Result<(), FlowError> {
    require_initialized(directory)?;
    let before = repo
        .list_worktrees()
        .map_err(|error| FlowError::git("list worktrees", error))?;
    repo.prune_worktrees()
        .map_err(|error| FlowError::git("prune worktrees", error))?;
    let after = repo
        .list_worktrees()
        .map_err(|error| FlowError::git("list worktrees", error))?;
    worktree_paths::sweep_markers(repo)
        .map_err(|error| FlowError::git("sweep worktree provenance markers", error))?;
    let remaining = after
        .iter()
        .map(|entry| entry.path.as_path())
        .collect::<std::collections::BTreeSet<_>>();
    let mut pruned = false;
    for entry in before {
        if !remaining.contains(entry.path.as_path()) {
            println!("Pruned worktree entry at {}", entry.path.display());
            pruned = true;
        }
    }
    if !pruned {
        println!("No stale worktree entries found");
    }
    Ok(())
}

fn path(directory: &Path, repo: &Repo, matches: &ArgMatches) -> Result<(), FlowError> {
    let config = initialized_config(directory)?;
    let branch = matches
        .get_one::<String>("branch")
        .expect("required branch argument");
    let path = worktree_paths::compute_path(&config, repo, branch)
        .map_err(|error| FlowError::git("compute worktree path", error))?;
    println!("{}", path.display());
    Ok(())
}
