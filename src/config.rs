use std::collections::BTreeMap;

use crate::git::{self, ConfigScope};

#[path = "config/load.rs"]
mod load;
#[path = "config/shared.rs"]
mod shared;

pub(crate) use load::{is_initialized, load as load_config, load_shared};
pub(crate) use shared::{copy_shared_to_local, shared_status, sync_shared_to_local};

const BASE: &str = "base";
const TOPIC: &str = "topic";

pub(crate) fn parse_bool(value: &str) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" => true,
        "false" | "no" | "off" | "0" | "" => false,
        _ => value.parse::<i64>().is_ok_and(|number| number != 0),
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BranchConfig {
    pub branch_type: String,
    pub parent: String,
    pub start_point: String,
    pub upstream_strategy: String,
    pub downstream_strategy: String,
    pub prefix: String,
    pub auto_update: bool,
    pub tag: bool,
    pub tag_prefix: String,
    pub worktree: bool,
    pub note: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub version: String,
    pub branches: BTreeMap<String, BranchConfig>,
    pub remote: String,
    pub command_config: BTreeMap<String, String>,
}

impl Config {
    pub fn resolve_branch_name(&self, name: &str) -> Option<&str> {
        if let Some((canonical, _)) = self.branches.get_key_value(name) {
            return Some(canonical);
        }
        self.branches
            .keys()
            .find(|candidate| candidate.eq_ignore_ascii_case(name))
            .map(String::as_str)
    }

    pub fn trunk_branch(&self) -> Option<&str> {
        self.branches
            .iter()
            .find(|(_, branch)| branch.branch_type == BASE && branch.parent.is_empty())
            .map(|(name, _)| name.as_str())
    }
}

#[derive(Clone, Debug, Default)]
pub struct ConfigOverrides {
    pub main_branch: String,
    pub develop_branch: String,
    pub production_branch: String,
    pub staging_branch: String,
    pub feature_prefix: String,
    pub bugfix_prefix: String,
    pub release_prefix: String,
    pub hotfix_prefix: String,
    pub support_prefix: String,
    pub tag_prefix: String,
}

fn base_branch(parent: &str, upstream: &str, downstream: &str, auto_update: bool) -> BranchConfig {
    BranchConfig {
        branch_type: BASE.to_owned(),
        parent: parent.to_owned(),
        upstream_strategy: upstream.to_owned(),
        downstream_strategy: downstream.to_owned(),
        auto_update,
        ..BranchConfig::default()
    }
}

fn topic_branch(
    parent: &str,
    start_point: &str,
    upstream: &str,
    downstream: &str,
    prefix: &str,
    tag: bool,
) -> BranchConfig {
    BranchConfig {
        branch_type: TOPIC.to_owned(),
        parent: parent.to_owned(),
        start_point: start_point.to_owned(),
        upstream_strategy: upstream.to_owned(),
        downstream_strategy: downstream.to_owned(),
        prefix: prefix.to_owned(),
        tag,
        tag_prefix: String::new(),
        ..BranchConfig::default()
    }
}

pub fn default_config() -> Config {
    let mut branches = BTreeMap::new();
    branches.insert("main".to_owned(), base_branch("", "none", "none", false));
    branches.insert(
        "develop".to_owned(),
        base_branch("main", "merge", "merge", true),
    );
    branches.insert(
        "feature".to_owned(),
        topic_branch("develop", "develop", "merge", "rebase", "feature/", false),
    );
    branches.insert(
        "bugfix".to_owned(),
        topic_branch("develop", "develop", "merge", "rebase", "bugfix/", false),
    );
    branches.insert(
        "release".to_owned(),
        topic_branch("main", "develop", "merge", "merge", "release/", true),
    );
    branches.insert(
        "hotfix".to_owned(),
        topic_branch("main", "main", "merge", "rebase", "hotfix/", true),
    );
    branches.insert(
        "support".to_owned(),
        topic_branch("main", "main", "none", "none", "support/", false),
    );

    Config {
        version: "1.0".to_owned(),
        branches,
        remote: "origin".to_owned(),
        command_config: BTreeMap::new(),
    }
}

pub fn preset_config(preset: &str) -> Config {
    match preset {
        "github" => github_flow_config(),
        "gitlab" => gitlab_flow_config(),
        "classic" => default_config(),
        _ => default_config(),
    }
}

fn github_flow_config() -> Config {
    let mut branches = BTreeMap::new();
    branches.insert("main".to_owned(), base_branch("", "none", "none", false));
    branches.insert(
        "feature".to_owned(),
        topic_branch("main", "main", "merge", "rebase", "feature/", false),
    );
    Config {
        version: "1.0".to_owned(),
        branches,
        remote: "origin".to_owned(),
        command_config: BTreeMap::new(),
    }
}

fn gitlab_flow_config() -> Config {
    let mut branches = BTreeMap::new();
    branches.insert(
        "production".to_owned(),
        base_branch("", "none", "none", false),
    );
    branches.insert(
        "staging".to_owned(),
        base_branch("production", "merge", "merge", false),
    );
    branches.insert(
        "main".to_owned(),
        base_branch("staging", "merge", "merge", false),
    );
    branches.insert(
        "feature".to_owned(),
        topic_branch("main", "main", "merge", "rebase", "feature/", false),
    );
    branches.insert(
        "hotfix".to_owned(),
        topic_branch(
            "production",
            "production",
            "merge",
            "merge",
            "hotfix/",
            false,
        ),
    );
    Config {
        version: "1.0".to_owned(),
        branches,
        remote: "origin".to_owned(),
        command_config: BTreeMap::new(),
    }
}

fn rename_branch(config: &mut Config, old_name: &str, new_name: &str) {
    if old_name == new_name {
        return;
    }
    if let Some(branch) = config.branches.remove(old_name) {
        config.branches.insert(new_name.to_owned(), branch);
    }
    for branch in config.branches.values_mut() {
        if branch.parent == old_name {
            branch.parent = new_name.to_owned();
        }
        if branch.start_point == old_name {
            branch.start_point = new_name.to_owned();
        }
    }
}

pub fn apply_overrides(config: &mut Config, overrides: &ConfigOverrides) {
    for (old_name, new_name) in [
        ("production", overrides.production_branch.as_str()),
        ("staging", overrides.staging_branch.as_str()),
        ("main", overrides.main_branch.as_str()),
    ] {
        if !new_name.is_empty() {
            rename_branch(config, old_name, new_name);
        }
    }

    if !overrides.develop_branch.is_empty() {
        let mut develop = config.branches.remove("develop").unwrap_or_default();
        if !overrides.main_branch.is_empty() {
            develop.parent.clone_from(&overrides.main_branch);
        }
        config
            .branches
            .insert(overrides.develop_branch.clone(), develop);
        for branch in config.branches.values_mut() {
            if branch.parent == "develop" {
                branch.parent.clone_from(&overrides.develop_branch);
            }
            if branch.start_point == "develop" {
                branch.start_point.clone_from(&overrides.develop_branch);
            }
        }
    } else if !overrides.main_branch.is_empty()
        && let Some(develop) = config.branches.get_mut("develop")
    {
        develop.parent.clone_from(&overrides.main_branch);
    }

    for (branch_name, prefix) in [
        ("feature", overrides.feature_prefix.as_str()),
        ("bugfix", overrides.bugfix_prefix.as_str()),
        ("release", overrides.release_prefix.as_str()),
        ("hotfix", overrides.hotfix_prefix.as_str()),
        ("support", overrides.support_prefix.as_str()),
    ] {
        if !prefix.is_empty() {
            config
                .branches
                .entry(branch_name.to_owned())
                .or_default()
                .prefix = prefix.to_owned();
        }
    }

    if !overrides.tag_prefix.is_empty() {
        for branch_name in ["release", "hotfix"] {
            let branch = config.branches.entry(branch_name.to_owned()).or_default();
            branch.tag_prefix.clone_from(&overrides.tag_prefix);
            branch.tag = true;
        }
    }
}

pub fn avh_config_exists(directory: &std::path::Path) -> Result<bool, String> {
    for key in ["gitflow.branch.master", "gitflow.prefix.feature"] {
        if git::read_config(directory, key, &ConfigScope::Default)?.is_some_and(|v| !v.is_empty()) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn import_avh_config(directory: &std::path::Path) -> Result<Config, String> {
    let entries = git::read_config_entries(directory, "^gitflow\\.", &ConfigScope::Default)?;
    let values: BTreeMap<_, _> = entries.into_iter().collect();
    let mut config = default_config();
    config.command_config.clone_from(&values);
    if let Some(remote) = values
        .get("gitflow.origin")
        .filter(|value| !value.is_empty())
    {
        config.remote.clone_from(remote);
    }

    for (avh_name, our_name) in [("master", "main"), ("develop", "develop")] {
        if let Some(branch_name) = values
            .get(&format!("gitflow.branch.{avh_name}"))
            .filter(|value| !value.is_empty())
        {
            rename_branch(&mut config, our_name, branch_name);
        }
    }

    for (avh_name, our_name) in [
        ("feature", "feature"),
        ("bugfix", "bugfix"),
        ("release", "release"),
        ("hotfix", "hotfix"),
        ("support", "support"),
    ] {
        if let (Some(prefix), Some(branch)) = (
            values
                .get(&format!("gitflow.prefix.{avh_name}"))
                .filter(|value| !value.is_empty()),
            config.branches.get_mut(our_name),
        ) {
            branch.prefix.clone_from(prefix);
        }
    }

    if let Some(prefix) = values
        .get("gitflow.prefix.versiontag")
        .filter(|value| !value.is_empty())
    {
        for name in ["release", "hotfix"] {
            if let Some(branch) = config.branches.get_mut(name) {
                branch.tag_prefix.clone_from(prefix);
                branch.tag = true;
            }
        }
    }
    Ok(config)
}

pub fn save_config(
    directory: &std::path::Path,
    config: &Config,
    scope: &ConfigScope,
) -> Result<(), String> {
    git::write_config(directory, "gitflow.version", &config.version, scope)?;
    for (name, branch) in &config.branches {
        let key = |property: &str| format!("gitflow.branch.{name}.{property}");
        git::write_config(directory, &key("type"), &branch.branch_type, scope)?;
        for (property, value) in [
            ("parent", &branch.parent),
            ("startPoint", &branch.start_point),
            ("upstreamStrategy", &branch.upstream_strategy),
            ("downstreamStrategy", &branch.downstream_strategy),
            ("prefix", &branch.prefix),
        ] {
            if !value.is_empty() {
                git::write_config(directory, &key(property), value, scope)?;
            }
        }
        git::write_config(
            directory,
            &key("autoUpdate"),
            if branch.auto_update { "true" } else { "false" },
            scope,
        )?;
        git::write_config(
            directory,
            &key("tag"),
            if branch.tag { "true" } else { "false" },
            scope,
        )?;
        if branch.branch_type == TOPIC {
            git::write_config(
                directory,
                &key("worktree"),
                if branch.worktree { "true" } else { "false" },
                scope,
            )?;
            if let Some(note) = branch.note {
                git::write_config(
                    directory,
                    &key("note"),
                    if note { "true" } else { "false" },
                    scope,
                )?;
            }
        }
        if !branch.tag_prefix.is_empty() {
            git::write_config(directory, &key("tagprefix"), &branch.tag_prefix, scope)?;
        }
    }
    Ok(())
}

pub fn mark_initialized(directory: &std::path::Path, scope: &ConfigScope) -> Result<(), String> {
    git::write_config(directory, "gitflow.initialized", "true", scope)
}
