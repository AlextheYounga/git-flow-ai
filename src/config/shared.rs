use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use crate::git::{self, ConfigScope};

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct SharedSyncResult {
    pub skipped_hook_keys: Vec<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct SharedConfigStatus {
    pub in_sync: bool,
    pub differing_keys: Vec<String>,
    pub skipped_hook_key: Option<String>,
}

pub(crate) fn copy_shared_to_local(directory: &Path, shared_path: &Path) -> Result<(), String> {
    sync_shared_to_local(directory, shared_path).map(|_| ())
}

pub(crate) fn sync_shared_to_local(
    directory: &Path,
    shared_path: &Path,
) -> Result<SharedSyncResult, String> {
    let shared_entries = read_shared_entries(directory, shared_path)?;
    let trust_hooks = trust_hooks(directory)?;
    let mut result = SharedSyncResult::default();
    let mut desired = BTreeMap::<String, Vec<String>>::new();
    let mut skipped = BTreeSet::new();

    for (key, value) in shared_entries {
        if !is_shared_managed_key(&key) {
            continue;
        }
        if is_hook_path_key(&key) && !trust_hooks {
            if skipped.insert(key.clone()) {
                result.skipped_hook_keys.push(key);
            }
            continue;
        }
        desired.entry(key).or_default().push(value);
    }

    let local_scope = ConfigScope::Local;
    for (key, values) in &desired {
        git::unset_config(directory, key, &local_scope)?;
        for value in values {
            git::add_config(directory, key, value, &local_scope)?;
        }
    }

    let local_entries = git::read_config_entries(directory, "^gitflow\\.", &local_scope)?;
    for (key, _) in local_entries {
        if is_shared_managed_key(&key) && !desired.contains_key(&key) {
            git::unset_config(directory, &key, &local_scope)?;
        }
    }
    Ok(result)
}

pub(crate) fn shared_status(
    directory: &Path,
    shared_path: &Path,
) -> Result<SharedConfigStatus, String> {
    let shared_entries = read_shared_entries(directory, shared_path)?;
    let trust_hooks = trust_hooks(directory)?;
    let mut shared_values = BTreeMap::<String, Vec<String>>::new();
    let mut skipped_hook_key = None;
    for (key, value) in shared_entries {
        if !is_shared_managed_key(&key) {
            continue;
        }
        if is_hook_path_key(&key) && !trust_hooks {
            if skipped_hook_key.is_none() {
                skipped_hook_key = Some(key);
            }
            continue;
        }
        shared_values.entry(key).or_default().push(value);
    }

    let mut local_values = BTreeMap::<String, Vec<String>>::new();
    for (key, value) in git::read_config_entries(directory, "^gitflow\\.", &ConfigScope::Local)? {
        if is_shared_managed_key(&key) {
            local_values.entry(key).or_default().push(value);
        }
    }

    let keys: BTreeSet<_> = shared_values.keys().chain(local_values.keys()).collect();
    let differing_keys: Vec<_> = keys
        .into_iter()
        .filter(|key| shared_values.get(*key) != local_values.get(*key))
        .cloned()
        .collect();
    Ok(SharedConfigStatus {
        in_sync: differing_keys.is_empty(),
        differing_keys,
        skipped_hook_key,
    })
}

fn read_shared_entries(
    directory: &Path,
    shared_path: &Path,
) -> Result<Vec<(String, String)>, String> {
    git::read_config_entries(
        directory,
        "^gitflow\\.",
        &ConfigScope::File(shared_path.to_path_buf()),
    )
    .map_err(|error| {
        format!(
            "shared config file {} is invalid or unparsable: {error}",
            shared_path.display()
        )
    })
}

fn trust_hooks(directory: &Path) -> Result<bool, String> {
    Ok(git::read_config(
        directory,
        "gitflow.shared.trustHooks",
        &ConfigScope::Default,
    )?
    .is_some_and(|value| super::parse_bool(&value)))
}

fn is_shared_managed_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.starts_with("gitflow.")
        && !key.starts_with("gitflow.shared.")
        && !key.starts_with("gitflow.worktree.")
        && !(key.starts_with("gitflow.branch.") && key.ends_with(".base"))
}

fn is_hook_path_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("gitflow.path.hooks")
}
