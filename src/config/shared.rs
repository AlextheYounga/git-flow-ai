use std::{collections::BTreeMap, path::Path};

use crate::git::{self, ConfigScope};

pub(crate) fn copy_shared_to_local(directory: &Path, shared_path: &Path) -> Result<(), String> {
    let shared_scope = ConfigScope::File(shared_path.to_path_buf());
    let local_scope = ConfigScope::Local;
    let shared_entries = git::read_config_entries(directory, "^gitflow\\.", &shared_scope)?;
    let mut desired = BTreeMap::<String, Vec<String>>::new();
    for (key, value) in shared_entries {
        if is_shared_managed_key(&key) {
            desired.entry(key).or_default().push(value);
        }
    }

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
    Ok(())
}

fn is_shared_managed_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.starts_with("gitflow.")
        && !key.starts_with("gitflow.shared.")
        && !key.starts_with("gitflow.worktree.")
        && !(key.starts_with("gitflow.branch.") && key.ends_with(".base"))
}
