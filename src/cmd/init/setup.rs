use std::{
    collections::BTreeSet,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    config::{BranchConfig, Config, ConfigOverrides},
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

pub(super) fn initialized_scope(
    directory: &Path,
    requested_scope: &ConfigScope,
) -> Option<ConfigScope> {
    let scope = match requested_scope {
        ConfigScope::Default => ConfigScope::Local,
        scope => scope.clone(),
    };
    git::read_config(directory, "gitflow.version", &scope)
        .is_ok_and(|value| value.is_some_and(|value| !value.is_empty()))
        .then_some(scope)
}

pub(super) fn configured_message(scope: &ConfigScope, source_scope: &ConfigScope) -> String {
    match (scope, source_scope) {
        (ConfigScope::Default, ConfigScope::Local) => {
            "Git-flow is already configured in this repository.".to_owned()
        }
        (ConfigScope::Local, _) => "Git-flow is already configured in local config.".to_owned(),
        (ConfigScope::Global, _) => "Git-flow is already configured in global config.".to_owned(),
        (ConfigScope::System, _) => "Git-flow is already configured in system config.".to_owned(),
        (ConfigScope::File(path), _) => {
            format!("Git-flow is already configured in {}.", path.display())
        }
        _ => "Git-flow is already configured.".to_owned(),
    }
}

pub(super) fn valid_branch_name(directory: &Path, branch: &str) -> bool {
    Command::new("git")
        .args(["check-ref-format", "--branch", branch])
        .current_dir(directory)
        .output()
        .is_ok_and(|output| output.status.success())
}

pub(super) fn create_base_branches(repo: &Repo, config: &Config) -> Result<(), FlowError> {
    let has_commits = repo
        .has_commits()
        .map_err(|error| FlowError::git("check if repository has commits", error))?;
    let current_branch = if has_commits {
        repo.current_branch()
            .map_err(|error| FlowError::git("get current branch", error))?
    } else {
        None
    };

    let mut pending = Vec::new();
    for (name, branch) in &config.branches {
        if branch.branch_type == "base"
            && !repo
                .branch_exists(name)
                .map_err(|error| FlowError::git("check whether branch exists", error))?
        {
            pending.push((name.clone(), branch.parent.clone()));
        }
    }

    let mut ordered = Vec::with_capacity(pending.len());
    let mut added = BTreeSet::new();
    while ordered.len() < pending.len() {
        let previous_length = ordered.len();
        for (name, parent) in &pending {
            if added.contains(name) {
                continue;
            }
            let parent_ready = parent.is_empty()
                || repo
                    .branch_exists(parent)
                    .map_err(|error| FlowError::git("check parent branch", error))?
                || added.contains(parent);
            if parent_ready {
                ordered.push((name.clone(), parent.clone()));
                added.insert(name.clone());
            }
        }
        if ordered.len() == previous_length {
            break;
        }
    }

    for (name, parent) in ordered {
        repo.create_branch(&name, &parent)
            .map_err(|error| FlowError::git(format!("create base branch '{name}'"), error))?;
        println!("Created branch '{name}'");
    }

    if let Some(current_branch) = current_branch {
        let configured_base = config
            .branches
            .get(&current_branch)
            .is_some_and(|branch| branch.branch_type == "base");
        if !configured_base {
            repo.checkout(&current_branch)
                .map_err(|error| FlowError::git("checkout original branch", error))?;
        }
    }
    Ok(())
}

fn prompt_line(reader: &mut impl BufRead, prompt: &str) -> Result<String, FlowError> {
    print!("{prompt}");
    io::stdout()
        .flush()
        .map_err(|error| FlowError::git("write prompt", error.to_string()))?;
    read_line(reader)
}

pub(super) fn read_line(reader: &mut impl BufRead) -> Result<String, FlowError> {
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|error| FlowError::git("read configuration input", error.to_string()))?;
    Ok(line.trim().to_owned())
}

pub(super) fn confirm_create_repository(reader: &mut impl BufRead) -> Result<bool, FlowError> {
    let answer = prompt_line(reader, "No git repository here. Create one? [y/N]: ")?;
    Ok(matches!(answer.to_lowercase().as_str(), "y" | "yes"))
}

pub(super) fn interactive_overrides(
    reader: &mut impl BufRead,
    config: &Config,
) -> Result<ConfigOverrides, FlowError> {
    let main = config.trunk_branch().unwrap_or("main").to_owned();
    let develop = development_branch_name(config);
    let feature = branch_prefix(config, "feature", "feature/");
    let fix = branch_prefix(config, "fix", "fix/");
    let refactor = branch_prefix(config, "refactor", "refactor/");
    let release = branch_prefix(config, "release", "release/");
    let hotfix = branch_prefix(config, "hotfix", "hotfix/");
    let support = branch_prefix(config, "support", "support/");
    let tag = configured_tag_prefix(config);

    let mut overrides = ConfigOverrides::default();
    for (label, field) in [
        (
            format!("Branch name for production releases [{main}]: "),
            &mut overrides.main_branch,
        ),
        (
            format!("Branch name for development [{develop}]: "),
            &mut overrides.develop_branch,
        ),
        (
            format!("Feature branch prefix [{feature}]: "),
            &mut overrides.feature_prefix,
        ),
        (
            format!("Fix branch prefix [{fix}]: "),
            &mut overrides.fix_prefix,
        ),
        (
            format!("Refactor branch prefix [{refactor}]: "),
            &mut overrides.refactor_prefix,
        ),
        (
            format!("Release branch prefix [{release}]: "),
            &mut overrides.release_prefix,
        ),
        (
            format!("Hotfix branch prefix [{hotfix}]: "),
            &mut overrides.hotfix_prefix,
        ),
        (
            format!("Support branch prefix [{support}]: "),
            &mut overrides.support_prefix,
        ),
        (
            format!("Version tag prefix [{tag}]: "),
            &mut overrides.tag_prefix,
        ),
    ] {
        *field = prompt_line(reader, &label)?;
    }
    Ok(overrides)
}

fn branch_prefix(config: &Config, name: &str, fallback: &str) -> String {
    config
        .resolve_branch_name(name)
        .and_then(|canonical| config.branches.get(canonical))
        .map(|branch| branch.prefix.clone())
        .unwrap_or_else(|| fallback.to_owned())
}

fn development_branch_name(config: &Config) -> String {
    if config.branches.contains_key("develop") {
        return "develop".to_owned();
    }
    let trunk = config.trunk_branch();
    config
        .branches
        .iter()
        .find(|(name, branch)| {
            branch.branch_type == "base"
                && Some(name.as_str()) != trunk
                && Some(branch.parent.as_str()) == trunk
        })
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| "develop".to_owned())
}

fn configured_tag_prefix(config: &Config) -> String {
    for name in ["release", "hotfix"] {
        if let Some(branch) = config
            .resolve_branch_name(name)
            .and_then(|canonical| config.branches.get(canonical))
            && !branch.tag_prefix.is_empty()
        {
            return branch.tag_prefix.clone();
        }
    }
    String::new()
}

pub(super) fn custom_configuration(reader: &mut impl BufRead) -> Config {
    let trunk = prompt_line(
        reader,
        "? What's your trunk branch (holds production code)? [main] ",
    )
    .ok()
    .filter(|value| !value.is_empty())
    .unwrap_or_else(|| "main".to_owned());
    println!("✓ Trunk branch: {trunk}\n");
    println!("Configuration commands:");
    println!("  git-flow config add base <name> [<parent>] [options...]");
    println!("  git-flow config add topic <name> <parent> [options...]");
    println!("  git-flow config rename base <old-name> <new-name>");
    println!("  git-flow config rename topic <old-name> <new-name>");
    println!("  git-flow config edit base <name> [options...]");
    println!("  git-flow config edit topic <name> [options...]");
    println!("  git-flow config delete base <name>");
    println!("  git-flow config delete topic <name>");
    println!("  git-flow config list");
    println!("\nUse these commands to configure your workflow after initialization.");

    let mut branches = std::collections::BTreeMap::new();
    branches.insert(
        trunk,
        BranchConfig {
            branch_type: "base".to_owned(),
            upstream_strategy: "none".to_owned(),
            downstream_strategy: "none".to_owned(),
            ..BranchConfig::default()
        },
    );
    Config {
        version: "1.0".to_owned(),
        branches,
        remote: "origin".to_owned(),
        command_config: crate::config::default_command_config(),
    }
}

pub(super) fn shared_config_path(directory: &Path, repo: Option<&Repo>) -> PathBuf {
    repo.map_or_else(
        || directory.join(".gitflow"),
        |repo| repo.work_tree().join(".gitflow"),
    )
}
