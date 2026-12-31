use std::path::{Path, PathBuf};

use crate::{
    config::{self, Config},
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

pub(crate) const DEFAULT_PATH_TEMPLATE: &str = ".worktrees/{{ branch }}";
pub(crate) const DEFAULT_EXCLUDE_PATTERN: &str = "/.worktrees/";
pub(crate) const MARKER_PREFIX: &str = "gitflow.worktree.";
pub(crate) const MARKER_SUFFIX: &str = ".managed";

pub(crate) fn ensure_default_directory_excluded(repo: &Repo) -> Result<(), String> {
    let exclude_path = repo.common_git_dir()?.join("info").join("exclude");
    let contents = match std::fs::read_to_string(&exclude_path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(format!(
                "failed to read {}: {error}",
                exclude_path.display()
            ));
        }
    };
    if contents
        .lines()
        .any(|line| line.trim_end_matches('\r') == DEFAULT_EXCLUDE_PATTERN)
    {
        return Ok(());
    }

    let parent = exclude_path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", exclude_path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&exclude_path)
        .map_err(|error| format!("failed to open {}: {error}", exclude_path.display()))?;
    use std::io::Write;
    if !contents.is_empty() && !contents.ends_with('\n') {
        writeln!(file)
            .map_err(|error| format!("failed to write {}: {error}", exclude_path.display()))?;
    }
    writeln!(file, "{DEFAULT_EXCLUDE_PATTERN}")
        .map_err(|error| format!("failed to write {}: {error}", exclude_path.display()))?;
    Ok(())
}

pub(crate) fn marker_key(branch: &str) -> String {
    format!("{MARKER_PREFIX}{branch}{MARKER_SUFFIX}")
}

pub(crate) fn mark_managed(repo: &Repo, branch: &str) -> Result<(), String> {
    git::write_config(
        repo.work_tree(),
        &marker_key(branch),
        "true",
        &ConfigScope::Local,
    )
}

pub(crate) fn clear_marker(repo: &Repo, branch: &str) -> Result<(), String> {
    git::unset_config(repo.work_tree(), &marker_key(branch), &ConfigScope::Local)
}

pub(crate) fn managed_branches(repo: &Repo) -> Result<Vec<String>, String> {
    let entries = git::read_config_entries(
        repo.work_tree(),
        r"^gitflow\.worktree\..*\.managed$",
        &ConfigScope::Local,
    )?;
    let mut values = std::collections::BTreeMap::new();
    for (key, value) in entries {
        let Some(branch) = key
            .strip_prefix(MARKER_PREFIX)
            .and_then(|key| key.strip_suffix(MARKER_SUFFIX))
        else {
            continue;
        };
        values.insert(branch.to_owned(), value.trim().to_owned());
    }
    Ok(values
        .into_iter()
        .filter_map(|(branch, value)| config::parse_bool(&value).then_some(branch))
        .collect())
}

pub(crate) fn sweep_markers(repo: &Repo) -> Result<(), String> {
    let live = repo
        .list_worktrees()?
        .into_iter()
        .filter(|entry| !entry.branch.is_empty())
        .map(|entry| entry.branch)
        .collect::<std::collections::BTreeSet<_>>();
    let entries = git::read_config_entries(
        repo.work_tree(),
        r"^gitflow\.worktree\..*\.managed$",
        &ConfigScope::Local,
    )?;
    let branches = entries
        .into_iter()
        .filter_map(|(key, _)| {
            key.strip_prefix(MARKER_PREFIX)
                .and_then(|key| key.strip_suffix(MARKER_SUFFIX))
                .map(str::to_owned)
        })
        .collect::<std::collections::BTreeSet<_>>();
    for branch in branches.difference(&live) {
        clear_marker(repo, branch)?;
    }
    Ok(())
}

pub(crate) fn compute_path(config: &Config, repo: &Repo, branch: &str) -> Result<PathBuf, String> {
    if branch.trim().is_empty() {
        return Err("branch name must not be empty".to_owned());
    }
    let main = repo.main_work_tree()?;
    let (topic_type, branch_name) = split_topic_branch(config, branch);
    let template = config
        .command_config
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("gitflow.worktreepath"))
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_PATH_TEMPLATE);

    let repo_name = main
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let expanded = replace_placeholders(template, |name| match name {
        "repo" => Some(repo_name.to_owned()),
        "branch" => Some(branch.to_owned()),
        "branchName" => Some(branch_name.clone()),
        "topicType" => Some(topic_type.clone()),
        _ => None,
    });

    if expanded == "~" || expanded.starts_with("~/") || expanded.starts_with("~\\") {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .ok_or_else(|| "could not expand '~' in worktree path template".to_owned())?;
        let rest = expanded.get(2..).unwrap_or_default();
        return Ok(clean_path(
            PathBuf::from(home).join(path_from_slashes(rest)),
        ));
    }
    let path = path_from_slashes(&expanded);
    Ok(clean_path(if path.is_absolute() {
        path
    } else {
        main.join(path)
    }))
}

pub(crate) fn resolve_target(
    invocation_directory: &Path,
    config: &Config,
    repo: &Repo,
    branch: &str,
    path_override: &str,
) -> Result<PathBuf, String> {
    if !path_override.trim().is_empty() {
        let path = path_from_slashes(path_override.trim());
        return Ok(if path.is_absolute() {
            path
        } else {
            invocation_directory.join(path)
        });
    }
    compute_path(config, repo, branch)
}

pub(crate) fn target_is_occupied(path: &Path) -> Result<bool, String> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.to_string()),
    };
    if !metadata.is_dir() {
        return Ok(true);
    }
    std::fs::read_dir(path)
        .map(|entries| entries.count() > 0)
        .map_err(|error| error.to_string())
}

pub(crate) fn create_at(
    invocation_directory: &Path,
    config: &Config,
    repo: &Repo,
    branch: &str,
    path_override: &str,
    force: bool,
) -> Result<PathBuf, FlowError> {
    let target = resolve_target(invocation_directory, config, repo, branch, path_override)
        .map_err(|error| FlowError::git("compute worktree path", error))?;
    if target_is_occupied(&target).map_err(|error| FlowError::git("inspect target path", error))? {
        if !force {
            return Err(FlowError::WorktreePathOccupied(
                target.display().to_string(),
            ));
        }
        remove_obstruction(repo, &target)?;
    }
    let parent = target.parent().ok_or_else(|| {
        FlowError::git(
            "create worktree parent directory",
            "worktree path has no parent",
        )
    })?;
    std::fs::create_dir_all(parent).map_err(|error| {
        FlowError::git(
            "create worktree parent directory",
            format!("{}: {error}", parent.display()),
        )
    })?;
    repo.add_worktree(&target, branch).map_err(|error| {
        FlowError::git(
            "add worktree",
            format!("failed to add worktree at {}: {error}", target.display()),
        )
    })?;
    if let Err(error) = mark_managed(repo, branch) {
        eprintln!("Warning: failed to record worktree provenance for '{branch}': {error}");
    }
    Ok(target)
}

pub(crate) fn is_present(path: &Path) -> Result<bool, String> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.to_string()),
    };
    if !metadata.is_dir() {
        return Ok(false);
    }
    match std::fs::symlink_metadata(path.join(".git")) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn remove_obstruction(repo: &Repo, target: &Path) -> Result<(), FlowError> {
    let metadata = std::fs::metadata(target).map_err(|error| {
        FlowError::git(
            "inspect target path",
            format!("{}: {error}", target.display()),
        )
    })?;
    if !metadata.is_dir() {
        return Err(FlowError::WorktreeRemovalRefused {
            path: target.display().to_string(),
            reason: "it is a file, not a directory".to_owned(),
        });
    }
    if repo
        .list_worktrees()
        .map_err(|error| FlowError::git("list worktrees", error))?
        .iter()
        .any(|entry| git::same_path(&entry.path, target))
    {
        return Err(FlowError::WorktreeRemovalRefused {
            path: target.display().to_string(),
            reason: "it is a registered worktree of this repository; 'git flow worktree remove <branch>' removes it safely"
                .to_owned(),
        });
    }
    match std::fs::symlink_metadata(target.join(".git")) {
        Ok(_) => {
            return Err(FlowError::WorktreeRemovalRefused {
                path: target.display().to_string(),
                reason: "it contains a .git entry, so it looks like a repository".to_owned(),
            });
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(FlowError::git(
                "inspect target path",
                format!("{}: {error}", target.display()),
            ));
        }
    }
    std::fs::remove_dir_all(target).map_err(|error| {
        FlowError::git(
            "remove the directory in the way",
            format!("{}: {error}", target.display()),
        )
    })?;
    println!("Removed {} to make room for the worktree", target.display());
    Ok(())
}

pub(crate) fn relative_display_path(base: &Path, path: &Path) -> PathBuf {
    let base = std::fs::canonicalize(base).unwrap_or_else(|_| base.to_owned());
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let base_components = base.components().collect::<Vec<_>>();
    let path_components = path.components().collect::<Vec<_>>();
    let common = base_components
        .iter()
        .zip(&path_components)
        .take_while(|(left, right)| left == right)
        .count();
    if common == 0 && base.is_absolute() && path.is_absolute() {
        return path;
    }
    let mut relative = PathBuf::new();
    for component in &base_components[common..] {
        if !matches!(component, std::path::Component::RootDir) {
            relative.push("..");
        }
    }
    for component in &path_components[common..] {
        relative.push(component.as_os_str());
    }
    relative
}

fn split_topic_branch(config: &Config, branch: &str) -> (String, String) {
    config
        .branches
        .iter()
        .filter(|(_, item)| item.branch_type == "topic" && branch.starts_with(&item.prefix))
        .max_by(|(left_name, left), (right_name, right)| {
            left.prefix
                .len()
                .cmp(&right.prefix.len())
                .then_with(|| right_name.cmp(left_name))
        })
        .map_or_else(
            || (String::new(), branch.to_owned()),
            |(name, item)| (name.clone(), branch[item.prefix.len()..].to_owned()),
        )
}

fn replace_placeholders(template: &str, mut resolve: impl FnMut(&str) -> Option<String>) -> String {
    let bytes = template.as_bytes();
    let mut result = String::with_capacity(template.len());
    let mut cursor = 0;
    while let Some(open) = template[cursor..].find("{{") {
        let open = cursor + open;
        result.push_str(&template[cursor..open]);
        let Some(close_offset) = template[open + 2..].find("}}") else {
            result.push_str(&template[open..]);
            return result;
        };
        let close = open + 2 + close_offset;
        let name = template[open + 2..close].trim();
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_');
        if valid {
            if let Some(value) = resolve(name) {
                result.push_str(&value);
            } else {
                result.push_str(&template[open..close + 2]);
            }
        } else {
            result.push_str(&template[open..close + 2]);
        }
        cursor = close + 2;
        if cursor >= bytes.len() {
            break;
        }
    }
    result.push_str(&template[cursor..]);
    result
}

fn path_from_slashes(value: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(value.replace('/', std::path::MAIN_SEPARATOR_STR))
    } else {
        PathBuf::from(value)
    }
}

fn clean_path(path: PathBuf) -> PathBuf {
    let mut cleaned = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !cleaned.pop() && !path.is_absolute() {
                    cleaned.push("..");
                }
            }
            component => cleaned.push(component.as_os_str()),
        }
    }
    cleaned
}
