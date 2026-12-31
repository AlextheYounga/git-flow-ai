use clap::Command;

use crate::{config, errors::FlowError, git::Repo};

pub fn command() -> Command {
    Command::new("overview").about("Show workflow configuration and active topic branches")
}

pub fn run() -> Result<(), FlowError> {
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
    let (trunks, child_bases): (Vec<_>, Vec<_>) = config
        .branches
        .iter()
        .filter(|(_, branch)| branch.branch_type == "base")
        .partition(|(_, branch)| branch.parent.is_empty());

    println!("Base branches:");
    println!("==============");
    for (name, _) in trunks {
        println!("  {name} (root)");
    }
    for (name, branch) in child_bases {
        print!("  {name} → {}", branch.parent);
        if branch.auto_update {
            print!(" [auto-update]");
        }
        println!();
    }
    println!();

    let topic_types: Vec<_> = config
        .branches
        .iter()
        .filter(|(_, branch)| branch.branch_type == "topic")
        .collect();
    println!("Topic branch types:");
    println!("===================");
    for (_, branch) in &topic_types {
        println!("{}*:", branch.prefix);
        println!("  Parent: {}", branch.parent);
        if !branch.start_point.is_empty() && branch.start_point != branch.parent {
            println!("  Start point: {}", branch.start_point);
        }
        println!(
            "  {} into {}, {} from {}",
            merge_strategy_description(&branch.upstream_strategy, true),
            branch.parent,
            merge_strategy_description(&branch.downstream_strategy, false),
            branch.parent
        );
        if branch.tag {
            println!("  Creates tags on finish");
        }
        println!();
    }

    let branches = repo
        .local_branches()
        .map_err(|error| FlowError::git("list branches", error))?;
    let current_branch = repo
        .current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?;
    println!("Active topic branches:");
    println!("======================");
    let mut active = Vec::new();
    for branch_name in branches {
        if let Some((topic_type, _)) = topic_types
            .iter()
            .find(|(_, branch)| branch_name.starts_with(&branch.prefix))
        {
            active.push((branch_name, topic_type.as_str()));
        }
    }
    if active.is_empty() {
        println!("  No active topic branches");
    } else {
        for (branch_name, topic_type) in active {
            let marker = if current_branch.as_deref() == Some(&branch_name) {
                "* "
            } else {
                "  "
            };
            println!("{marker}{branch_name} ({topic_type})");
        }
    }
    Ok(())
}

fn merge_strategy_description(strategy: &str, upstream: bool) -> &str {
    match (strategy, upstream) {
        ("merge", _) => "Merges",
        ("rebase", true) => "Rebases onto parent then merges",
        ("rebase", false) => "Rebases onto",
        ("squash", true) => "Squashes and merges",
        ("squash", false) => "Squash-merges",
        _ => strategy,
    }
}
