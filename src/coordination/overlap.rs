use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::{
    config::{self, BranchConfig, Config},
    git::{Repo, output_detail, output_in_worktree},
};

const MAX_OVERLAP_BRANCHES: usize = 3;

pub(crate) struct BranchOverlap {
    pub branch: String,
    pub files: BTreeSet<String>,
    pub worktree: Option<PathBuf>,
    pub last_commit: Option<String>,
}

/// Find other active topic branches that touch files staged on the current
/// branch. Branch tips and checked-out worktrees both count, so overlap is
/// visible before either agent commits.
pub(crate) fn staged_overlaps(repo: &Repo) -> Result<Vec<BranchOverlap>, String> {
    let Some(current) = repo.current_branch().ok().flatten() else {
        return Ok(Vec::new());
    };
    let staged = changed_paths(repo, &["diff", "--cached", "--name-only"])?;
    if staged.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(config) = config::load_config(repo.work_tree()) else {
        return Ok(Vec::new());
    };
    let worktrees = repo.list_worktrees().unwrap_or_default();
    let mut overlaps = Vec::new();
    for branch in repo.local_branches()? {
        if branch == current {
            continue;
        }
        let Some(branch_config) = topic_config(&config, &branch) else {
            continue;
        };
        let Some(base) = merge_base(repo, &branch_config.parent, &branch) else {
            continue;
        };
        let mut branch_paths =
            changed_paths(repo, &["diff", "--name-only", &format!("{base}..{branch}")]).unwrap_or_default();
        let worktree_entry = worktrees.iter().find(|entry| entry.branch == branch);
        if let Some(entry) = worktree_entry {
            branch_paths.extend(worktree_changes(&entry.path));
        }
        let files: BTreeSet<String> = staged.intersection(&branch_paths).cloned().collect();
        if files.is_empty() {
            continue;
        }
        let worktree = worktree_entry.map(|entry| entry.path.clone());
        let last_commit = last_commit(repo, &branch);
        overlaps.push(BranchOverlap { branch, files, worktree, last_commit });
        if overlaps.len() >= MAX_OVERLAP_BRANCHES {
            break;
        }
    }
    Ok(overlaps)
}

fn topic_config<'a>(config: &'a Config, branch: &str) -> Option<&'a BranchConfig> {
    config
        .branches
        .values()
        .filter(|branch_config| {
            branch_config.branch_type == "topic"
                && !branch_config.prefix.is_empty()
                && branch.starts_with(&branch_config.prefix)
        })
        .max_by_key(|branch_config| branch_config.prefix.len())
}

fn merge_base(repo: &Repo, parent: &str, branch: &str) -> Option<String> {
    let output = repo.output(["merge-base", parent, branch]).ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

fn changed_paths(repo: &Repo, args: &[&str]) -> Result<BTreeSet<String>, String> {
    let output = repo.output(args)?;
    if !output.status.success() {
        return Err(output_detail(&output));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

fn worktree_changes(path: &Path) -> BTreeSet<String> {
    let mut changes = isolated_paths(path, &["diff", "--name-only", "HEAD"]);
    changes.extend(isolated_paths(path, &["ls-files", "--others", "--exclude-standard"]));
    changes
}

fn isolated_paths(path: &Path, args: &[&str]) -> BTreeSet<String> {
    let Ok(output) = output_in_worktree(path, args) else {
        return BTreeSet::new();
    };
    if !output.status.success() {
        return BTreeSet::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn last_commit(repo: &Repo, branch: &str) -> Option<String> {
    let output = repo.output(["log", "-1", "--format=%s", branch]).ok()?;
    if !output.status.success() {
        return None;
    }
    let subject = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!subject.is_empty()).then_some(subject)
}
