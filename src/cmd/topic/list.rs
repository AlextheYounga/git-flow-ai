use clap::{Arg, ArgAction, ArgMatches, Command};
use std::collections;

use crate::{chronology::format_timestamp, errors::FlowError, git::Repo, workspace::Workspace, worktree};

pub(in crate::cmd) fn command(branch_type: &str) -> Command {
    Command::new("list").about(format!("List all {branch_type} branches")).arg(
        Arg::new("worktrees")
            .long("worktrees")
            .action(ArgAction::SetTrue)
            .help("Show each branch's worktree path, changes, and provenance"),
    )
}

pub(in crate::cmd) fn run(branch_type: &str, matches: &ArgMatches) -> Result<(), FlowError> {
    let Workspace { repo, config, .. } = Workspace::open_initialized()?;
    let branch_config = config
        .topic_branch(branch_type)
        .ok_or_else(|| FlowError::InvalidInput(format!("invalid branch type '{branch_type}'")))?;
    let branches = repo.local_branch_summaries().map_err(|error| FlowError::git("list branches", error))?;
    let topic_branches: Vec<_> = branches
        .into_iter()
        .filter_map(|branch| {
            let name = branch.name.strip_prefix(&branch_config.prefix)?.to_owned();
            Some((name, branch.last_commit_at))
        })
        .collect();

    if topic_branches.is_empty() {
        println!("No {branch_type} branches found");
        return Ok(());
    }

    let mut characters = branch_type.chars();
    let heading = characters
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().collect::<String>() + characters.as_str());
    println!("{heading} branches:");
    if matches.get_flag("worktrees") {
        let names = topic_branches.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>();
        let cells = worktree_cells(&repo, &branch_config.prefix, &names)?;
        let width = names.iter().map(|branch| branch.len()).max().unwrap_or_default();
        for (branch, last_commit_at) in topic_branches {
            println!(
                "  {branch:<width$}  {}  {}",
                format_timestamp(last_commit_at),
                cells.get(&branch).map_or("-", String::as_str)
            );
        }
    } else {
        for (branch, last_commit_at) in topic_branches {
            println!("  {branch}  {}", format_timestamp(last_commit_at));
        }
    }
    Ok(())
}

fn worktree_cells(
    repo: &Repo,
    prefix: &str,
    names: &[&str],
) -> Result<collections::BTreeMap<String, String>, FlowError> {
    let mut cells =
        names.iter().map(|name| ((*name).to_owned(), "-".to_owned())).collect::<collections::BTreeMap<_, _>>();
    let entries = repo.list_worktrees().map_err(|error| FlowError::git("list worktrees", error))?;
    let main = entries.iter().find(|entry| entry.main).map_or_else(|| repo.work_tree(), |entry| entry.path.as_path());
    let managed = worktree::managed_branches(repo)
        .map_err(|error| FlowError::git("list worktree provenance markers", error))?
        .into_iter()
        .collect::<collections::BTreeSet<_>>();

    for entry in entries.iter().filter(|entry| !entry.main && !entry.branch.is_empty()) {
        let Some(name) = entry.branch.strip_prefix(prefix) else {
            continue;
        };
        if !cells.contains_key(name) {
            continue;
        }
        let mut cell = worktree::relative_display_path(main, &entry.path).display().to_string();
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
