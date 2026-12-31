use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::git::{self, ConfigScope};

use super::{BranchConfig, Config, avh_config_exists, default_config, import_avh_config};

pub(crate) fn is_initialized(directory: &Path) -> Result<bool, String> {
    if git::read_config(directory, "gitflow.version", &ConfigScope::Default)?
        .is_some_and(|version| !version.is_empty())
    {
        return Ok(true);
    }
    avh_config_exists(directory)
}

pub(crate) fn load(directory: &Path) -> Result<Config, String> {
    let version = git::read_config(directory, "gitflow.version", &ConfigScope::Default)?;
    let Some(version) = version.filter(|value| !value.is_empty()) else {
        return if avh_config_exists(directory)? {
            import_avh_config(directory)
        } else {
            Ok(default_config())
        };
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

fn parse_branch_entries(entries: &[(String, String)]) -> BTreeMap<String, BranchConfig> {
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
        .into_iter()
        .map(|(name, properties)| {
            let branch = BranchConfig {
                branch_type: property(&properties, "type"),
                parent: property(&properties, "parent"),
                start_point: property(&properties, "startpoint"),
                upstream_strategy: property(&properties, "upstreamstrategy"),
                downstream_strategy: property(&properties, "downstreamstrategy"),
                prefix: property(&properties, "prefix"),
                auto_update: properties
                    .get("autoupdate")
                    .is_some_and(|value| parse_bool(value)),
                tag: properties.get("tag").is_some_and(|value| parse_bool(value)),
                tag_prefix: property(&properties, "tagprefix"),
                worktree: properties
                    .get("worktree")
                    .is_some_and(|value| parse_bool(value)),
                note: properties.get("note").map(|value| parse_bool(value)),
            };
            (name, branch)
        })
        .collect()
}

fn property(properties: &BTreeMap<String, String>, name: &str) -> String {
    properties.get(name).cloned().unwrap_or_default()
}

fn parse_bool(value: &str) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" => true,
        "false" | "no" | "off" | "0" | "" => false,
        _ => value.parse::<i64>().is_ok_and(|number| number != 0),
    }
}
