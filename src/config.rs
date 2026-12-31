use std::collections::BTreeMap;

use crate::git::{self, ConfigScope};

#[path = "config/load.rs"]
mod load;
#[path = "config/shared.rs"]
mod shared;

pub(crate) use load::{init_defaults, is_initialized, load as load_config, load_shared};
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

pub(crate) const NOTES_ENABLED_KEY: &str = "gitflow.notes.enabled";
pub(crate) const ALLOW_UNSAFE_MERGE_KEY: &str = "gitflow.merge.allowUnsafe";

impl Config {
    pub fn notes_enabled(&self) -> bool {
        self.command_config
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(NOTES_ENABLED_KEY))
            .is_none_or(|(_, value)| parse_bool(value))
    }

    pub fn allow_unsafe_merge(&self) -> bool {
        self.command_config
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(ALLOW_UNSAFE_MERGE_KEY))
            .is_some_and(|(_, value)| parse_bool(value))
    }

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
    pub fix_prefix: String,
    pub refactor_prefix: String,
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

pub(crate) fn default_command_config() -> BTreeMap<String, String> {
    BTreeMap::from([(NOTES_ENABLED_KEY.to_owned(), "true".to_owned())])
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
        "fix".to_owned(),
        topic_branch("develop", "develop", "merge", "rebase", "fix/", false),
    );
    branches.insert(
        "refactor".to_owned(),
        topic_branch("develop", "develop", "merge", "rebase", "refactor/", false),
    );
    let mut release = topic_branch("main", "develop", "merge", "merge", "release/", true);
    release.note = Some(false);
    branches.insert("release".to_owned(), release);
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
        command_config: default_command_config(),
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
        command_config: default_command_config(),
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
        command_config: default_command_config(),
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
    ] {
        if !new_name.is_empty() {
            rename_branch(config, old_name, new_name);
        }
    }

    let main_source = if config.branches.contains_key("main") {
        "main".to_owned()
    } else {
        config.trunk_branch().unwrap_or("main").to_owned()
    };
    let develop_source = if config.branches.contains_key("develop") {
        "develop".to_owned()
    } else {
        config
            .branches
            .iter()
            .find(|(name, branch)| {
                branch.branch_type == BASE
                    && name.as_str() != main_source
                    && branch.parent == main_source
            })
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| "develop".to_owned())
    };

    if !overrides.main_branch.is_empty() {
        rename_branch(config, &main_source, &overrides.main_branch);
    }
    let main_name = if overrides.main_branch.is_empty() {
        main_source
    } else {
        overrides.main_branch.clone()
    };

    if !overrides.develop_branch.is_empty() {
        let mut develop = config.branches.remove(&develop_source).unwrap_or_default();
        develop.parent.clone_from(&main_name);
        config
            .branches
            .insert(overrides.develop_branch.clone(), develop);
        for branch in config.branches.values_mut() {
            if branch.parent == develop_source {
                branch.parent.clone_from(&overrides.develop_branch);
            }
            if branch.start_point == develop_source {
                branch.start_point.clone_from(&overrides.develop_branch);
            }
        }
    } else if !overrides.main_branch.is_empty()
        && let Some(develop) = config.branches.get_mut(&develop_source)
    {
        develop.parent.clone_from(&main_name);
    }

    for (branch_name, prefix) in [
        ("feature", overrides.feature_prefix.as_str()),
        ("fix", overrides.fix_prefix.as_str()),
        ("refactor", overrides.refactor_prefix.as_str()),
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

pub fn save_config(
    directory: &std::path::Path,
    config: &Config,
    scope: &ConfigScope,
) -> Result<(), String> {
    git::write_config(directory, "gitflow.version", &config.version, scope)?;
    if let Some((_, value)) = config
        .command_config
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(NOTES_ENABLED_KEY))
    {
        git::write_config(directory, NOTES_ENABLED_KEY, value, scope)?;
    }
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
