use clap::Command;

use crate::{
    config::{self, BranchConfig},
    errors::FlowError,
    git::Repo,
};

pub(super) fn command() -> Command {
    Command::new("list")
        .about("List current git-flow configuration")
        .long_about(
            "List the current git-flow configuration showing all base branches and topic branch types.\n\n\
             Shows the branch hierarchy, merge strategies, and other settings.",
        )
}

pub(super) fn run() -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;

    if !config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        println!("Git-flow is not initialized in this repository.");
        println!("Run 'git-flow init' to set up git-flow configuration.");
        return Ok(());
    }

    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    if config.branches.is_empty() {
        println!("No git-flow configuration found.");
        return Ok(());
    }

    println!("Git-flow Configuration");
    println!("======================");
    println!();

    let mut trunks = Vec::new();
    let mut base_branches = Vec::new();
    let mut topic_types = Vec::new();
    for (name, branch) in &config.branches {
        match branch.branch_type.as_str() {
            "base" if branch.parent.is_empty() => trunks.push(name),
            "base" => base_branches.push(name),
            "topic" => topic_types.push(name),
            _ => {}
        }
    }
    trunks.sort();
    base_branches.sort();
    topic_types.sort();

    println!("Base branches:");
    println!("--------------");
    for name in trunks {
        println!("  {name} → (root)");
        println!("    Upstream: none, Downstream: none");
        println!();
    }
    for name in base_branches {
        let branch = &config.branches[name];
        println!("  {name} → {}", branch.parent);
        println!(
            "    Upstream: {}, Downstream: {}",
            branch.upstream_strategy, branch.downstream_strategy
        );
        if branch.auto_update {
            println!("    Auto-update: enabled");
        }
        println!();
    }

    if !topic_types.is_empty() {
        println!("Topic branch types:");
        println!("-------------------");
        for name in topic_types {
            print_topic_type(name, &config.branches[name]);
        }
    }

    println!("──────────────────────────────────────────────────────────");
    println!();
    println!("Configuration commands:");
    println!("  Add base branch:     git flow config add base <name> <parent>");
    println!("  Add topic type:      git flow config add topic <name> <parent> --prefix <prefix>");
    println!("  Edit base branch:    git flow config edit base <name> [options]");
    println!("  Edit topic type:     git flow config edit topic <name> [options]");
    println!("  Delete branch type:  git flow config delete <base|topic> <name>");
    println!();
    println!("Common options:");
    println!("  --upstream-strategy <merge|rebase|squash>");
    println!("  --downstream-strategy <merge|rebase>");
    println!("  --auto-update        Enable auto-update for base branches");
    println!("  --tag                Enable tag creation for topic types");
    println!();
    println!("For detailed help: git flow config --help");
    Ok(())
}

fn print_topic_type(name: &str, branch: &BranchConfig) {
    println!("{name}:");
    println!("  Parent: {}", branch.parent);
    let starting_point = if branch.start_point.is_empty() || branch.start_point == branch.parent {
        &branch.parent
    } else {
        &branch.start_point
    };
    println!("  Start point: {starting_point}");
    println!("  Prefix: {}", branch.prefix);
    println!(
        "  Upstream: {}, Downstream: {}",
        branch.upstream_strategy, branch.downstream_strategy
    );
    if branch.tag {
        println!("  Creates tags: yes");
        if !branch.tag_prefix.is_empty() {
            println!("  Tag prefix: {}", branch.tag_prefix);
        }
    } else {
        println!("  Creates tags: no");
    }
    println!();
}
