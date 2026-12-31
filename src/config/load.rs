use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::git::{self, ConfigScope};

use super::{BranchConfig, Config, default_config, parse_bool};

pub(crate) fn is_initialized(directory: &Path) -> Result<bool, String> {
    Ok(
        git::read_config(directory, "gitflow.version", &ConfigScope::Default)?
            .is_some_and(|version| !version.is_empty()),
    )
}

pub(crate) fn load(directory: &Path) -> Result<Config, String> {
    let version = git::read_config(directory, "gitflow.version", &ConfigScope::Default)?;
    let Some(version) = version.filter(|value| !value.is_empty()) else {
        return Ok(default_config());
    };

    let entries = git::read_config_entries(directory, "^gitflow\\.", &ConfigScope::Default)?;
    let command_config: BTreeMap<_, _> = entries.iter().cloned().collect();
    let remote = command_config
        .get("gitflow.origin")
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| "origin".to_owned());
    let branches = parse_branch_entries(&entries);
    if branches.is_empty() {
        return Ok(default_config());
    }

    Ok(Config {
        version,
        branches,
        remote,
        command_config,
    })
}

pub(crate) fn load_shared(directory: &Path, path: &Path) -> Result<Config, String> {
    let entries = git::read_config_entries(
        directory,
        "^gitflow\\.",
        &ConfigScope::File(PathBuf::from(path)),
    )?;
    let command_config: BTreeMap<_, _> = entries.iter().cloned().collect();
    let version = command_config
        .get("gitflow.version")
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| "1.0".to_owned());
    let remote = command_config
        .get("gitflow.origin")
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| "origin".to_owned());

    Ok(Config {
        version,
        branches: parse_branch_entries(&entries),
        remote,
        command_config,
    })
}

pub(crate) fn init_defaults(directory: &Path) -> Result<Config, String> {
    let mut entries = git::read_config_entries(directory, "^gitflow\\.", &ConfigScope::System)?;
    entries.extend(git::read_config_entries(
        directory,
        "^gitflow\\.",
        &ConfigScope::Global,
    )?);

    let version = entries
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("gitflow.version"))
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
        .cloned();
    let configured = collect_branch_properties(&entries);
    let complete_layout = version.is_some()
        && configured.values().any(|properties| {
            properties
                .get("type")
                .is_some_and(|branch_type| branch_type == "base")
        })
        && configured.values().any(|properties| {
            properties
                .get("type")
                .is_some_and(|branch_type| branch_type == "topic")
        });

    let mut config = default_config();
    if complete_layout {
        config.branches = configured
            .iter()
            .map(|(name, properties)| (name.clone(), branch_from_properties(properties)))
            .collect();
    } else {
        for (name, properties) in &configured {
            if let Some(existing) = config
                .branches
                .keys()
                .find(|candidate| candidate.eq_ignore_ascii_case(name))
                .cloned()
            {
                if let Some(branch) = config.branches.get_mut(&existing) {
                    apply_branch_properties(branch, properties);
                }
            } else if properties
                .get("type")
                .is_some_and(|branch_type| branch_type == "base" || branch_type == "topic")
            {
                config
                    .branches
                    .insert(name.clone(), branch_from_properties(properties));
            }
        }
    }

    if let Some(name) = config.resolve_branch_name("release").map(str::to_owned)
        && let Some(release) = config.branches.get_mut(&name)
        && release.note.is_none()
    {
        release.note = Some(false);
    }

    if let Some(version) = version {
        config.version = version;
    }
    if let Some(remote) = entries
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("gitflow.origin"))
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
    {
        config.remote.clone_from(remote);
    }
    let mut command_config: BTreeMap<_, _> = entries.into_iter().collect();
    command_config
        .entry(super::NOTES_ENABLED_KEY.to_owned())
        .or_insert_with(|| "true".to_owned());
    config.command_config = command_config;
    Ok(config)
}

fn collect_branch_properties(
    entries: &[(String, String)],
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut canonical_names = BTreeMap::<String, String>::new();
    let mut branch_properties = BTreeMap::<String, BTreeMap<String, String>>::new();

    for (key, value) in entries {
        let Some(rest) = key.strip_prefix("gitflow.branch.") else {
            continue;
        };
        let Some((raw_name, raw_property)) = rest.rsplit_once('.') else {
            continue;
        };
        if raw_name.is_empty() {
            continue;
        }
        let canonical_name = canonical_names
            .entry(raw_name.to_ascii_lowercase())
            .or_insert_with(|| raw_name.to_owned())
            .clone();
        branch_properties
            .entry(canonical_name)
            .or_default()
            .insert(raw_property.to_ascii_lowercase(), value.clone());
    }

    branch_properties
}

fn parse_branch_entries(entries: &[(String, String)]) -> BTreeMap<String, BranchConfig> {
    collect_branch_properties(entries)
        .into_iter()
        .map(|(name, properties)| (name, branch_from_properties(&properties)))
        .collect()
}

fn branch_from_properties(properties: &BTreeMap<String, String>) -> BranchConfig {
    let mut branch = BranchConfig::default();
    apply_branch_properties(&mut branch, properties);
    branch
}

fn apply_branch_properties(branch: &mut BranchConfig, properties: &BTreeMap<String, String>) {
    if let Some(value) = properties.get("type") {
        branch.branch_type.clone_from(value);
    }
    if let Some(value) = properties.get("parent") {
        branch.parent.clone_from(value);
    }
    if let Some(value) = properties.get("startpoint") {
        branch.start_point.clone_from(value);
    }
    if let Some(value) = properties.get("upstreamstrategy") {
        branch.upstream_strategy.clone_from(value);
    }
    if let Some(value) = properties.get("downstreamstrategy") {
        branch.downstream_strategy.clone_from(value);
    }
    if let Some(value) = properties.get("prefix") {
        branch.prefix.clone_from(value);
    }
    if let Some(value) = properties.get("autoupdate") {
        branch.auto_update = parse_bool(value);
    }
    if let Some(value) = properties.get("tag") {
        branch.tag = parse_bool(value);
    }
    if let Some(value) = properties.get("tagprefix") {
        branch.tag_prefix.clone_from(value);
    }
    if let Some(value) = properties.get("worktree") {
        branch.worktree = parse_bool(value);
    }
    if let Some(value) = properties.get("note") {
        branch.note = Some(parse_bool(value));
    }
}
