use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{config, errors::FlowError, git::Repo, worktree};

pub(super) fn command(branch_type: &str) -> Command {
    Command::new("list")
        .about(format!("List all {branch_type} branches"))
        .arg(
            Arg::new("worktrees")
                .long("worktrees")
                .action(ArgAction::SetTrue)
                .help("Show each branch's worktree path, changes, and provenance"),
        )
}

pub(super) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    if !config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        return Err(FlowError::NotInitialized);
    }

    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .branches
        .get(branch_type)
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let branches = repo
        .local_branches()
        .map_err(|error| FlowError::git("list branches", error))?;
    let topic_branches: Vec<_> = branches
        .iter()
        .filter_map(|branch| branch.strip_prefix(&branch_config.prefix))
        .collect();

    if topic_branches.is_empty() {
        println!("No {branch_type} branches found");
        return Ok(());
    }

    let mut characters = branch_type.chars();
    let heading = characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + characters.as_str()
    });
    println!("{heading} branches:");
    if matches.get_flag("worktrees") {
        let cells = worktree_cells(&repo, &branch_config.prefix, &topic_branches)?;
        let width = topic_branches
            .iter()
            .map(|branch| branch.len())
            .max()
            .unwrap_or_default();
        for branch in topic_branches {
            println!("  {branch:<width$}  {}", cells[branch]);
        }
    } else {
        for branch in topic_branches {
            println!("  {branch}");
        }
    }
    Ok(())
}

fn worktree_cells(
    repo: &Repo,
    prefix: &str,
    names: &[&str],
) -> Result<std::collections::BTreeMap<String, String>, FlowError> {
    let mut cells = names
        .iter()
        .map(|name| ((*name).to_owned(), "-".to_owned()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let entries = repo
        .list_worktrees()
        .map_err(|error| FlowError::git("list worktrees", error))?;
    let main = entries
        .iter()
        .find(|entry| entry.main)
        .map(|entry| entry.path.as_path())
        .unwrap_or_else(|| repo.work_tree());
    let managed = worktree::managed_branches(repo)
        .map_err(|error| FlowError::git("list worktree provenance markers", error))?
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();

    for entry in entries
        .iter()
        .filter(|entry| !entry.main && !entry.branch.is_empty())
    {
        let Some(name) = entry.branch.strip_prefix(prefix) else {
            continue;
        };
        if !cells.contains_key(name) {
            continue;
        }
        let mut cell = worktree::relative_display_path(main, &entry.path)
            .display()
            .to_string();
        match worktree::is_present(&entry.path) {
            Ok(false) => cell.push_str(" (missing)"),
            Ok(true) => match repo.worktree_change_count(&entry.path) {
                Ok(count) if count > 0 => cell.push_str(&format!(" [{count}]")),
                Ok(_) => {}
                Err(error) => eprintln!("Warning: {error}"),
            },
            Err(error) => eprintln!("Warning: {error}"),
        }
        if !managed.contains(&entry.branch) {
            cell.push_str(" (unmanaged)");
        }
        cells.insert(name.to_owned(), cell);
    }
    Ok(cells)
}
