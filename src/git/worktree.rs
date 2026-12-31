use std::path::{Component, Path, PathBuf};

use super::{Repo, output_at, output_detail};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WorktreeEntry {
    pub path: PathBuf,
    pub branch: String,
    pub head: String,
    pub detached: bool,
    pub bare: bool,
    pub main: bool,
}

impl Repo {
    pub fn list_worktrees(&self) -> Result<Vec<WorktreeEntry>, String> {
        let output = self.output(["worktree", "list", "--porcelain"])?;
        if !output.status.success() {
            return Err(format!(
                "failed to list worktrees: {}",
                output_detail(&output)
            ));
        }
        Ok(parse_worktrees(&String::from_utf8_lossy(&output.stdout)))
    }

    pub fn main_work_tree(&self) -> Result<PathBuf, String> {
        self.list_worktrees()?
            .into_iter()
            .find(|entry| entry.main)
            .map(|entry| entry.path)
            .ok_or_else(|| "Git did not report a main worktree".to_owned())
    }

    pub fn worktree_for_branch(&self, branch: &str) -> Result<Option<WorktreeEntry>, String> {
        Ok(self
            .list_worktrees()?
            .into_iter()
            .find(|entry| entry.branch == branch))
    }

    pub fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), String> {
        let output = self.output([
            std::ffi::OsStr::new("worktree"),
            std::ffi::OsStr::new("add"),
            path.as_os_str(),
            std::ffi::OsStr::new(branch),
        ])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "failed to add worktree at {}: {}",
                path.display(),
                output_detail(&output)
            ))
        }
    }

    pub fn remove_worktree(&self, path: &Path, force: bool) -> Result<(), String> {
        if same_path(path, &self.main_work_tree()?) {
            return Err(format!(
                "refusing to remove the main worktree at {}",
                path.display()
            ));
        }
        let mut args = vec![
            std::ffi::OsString::from("worktree"),
            std::ffi::OsString::from("remove"),
        ];
        if force {
            args.push("--force".into());
        }
        args.push(path.as_os_str().to_owned());
        let output = self.output(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "failed to remove worktree at {}: {}",
                path.display(),
                output_detail(&output)
            ))
        }
    }

    pub fn prune_worktrees(&self) -> Result<(), String> {
        let output = self.output(["worktree", "prune"])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "failed to prune worktrees: {}",
                output_detail(&output)
            ))
        }
    }

    pub fn detach_worktree(&self, path: &Path) -> Result<(), String> {
        if same_path(path, &self.main_work_tree()?) {
            return Err(format!(
                "refusing to detach the main worktree at {}",
                path.display()
            ));
        }
        let output = output_at(path, ["checkout", "--detach"])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "failed to detach worktree at {}: {}",
                path.display(),
                output_detail(&output)
            ))
        }
    }

    pub fn worktree_change_count(&self, path: &Path) -> Result<usize, String> {
        let output = output_at(path, ["status", "--porcelain", "--untracked-files=normal"])?;
        if !output.status.success() {
            return Err(format!(
                "failed to check status of worktree at {}: {}",
                path.display(),
                output_detail(&output)
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count())
    }

    pub fn worktree_operation_in_progress(
        &self,
        path: &Path,
    ) -> Result<Option<&'static str>, String> {
        let output = output_at(path, ["rev-parse", "--absolute-git-dir"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let git_dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        for (operation, marker) in [
            ("rebase", "rebase-merge"),
            ("rebase", "rebase-apply"),
            ("merge", "MERGE_HEAD"),
            ("bisect", "BISECT_LOG"),
            ("cherry-pick", "CHERRY_PICK_HEAD"),
            ("revert", "REVERT_HEAD"),
        ] {
            if git_dir.join(marker).exists() {
                return Ok(Some(operation));
            }
        }
        Ok(None)
    }
}

pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    let left = resolve_path(left);
    let right = resolve_path(right);
    if cfg!(windows) {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

pub(crate) fn is_within(child: &Path, parent: &Path) -> bool {
    let child = resolve_path(child);
    let parent = resolve_path(parent);
    if cfg!(windows) {
        let child = child.to_string_lossy().to_ascii_uppercase();
        let parent = parent.to_string_lossy().to_ascii_uppercase();
        child == parent
            || child
                .strip_prefix(&parent)
                .is_some_and(|rest| rest.starts_with(std::path::MAIN_SEPARATOR))
    } else {
        child == parent || child.starts_with(parent)
    }
}

fn resolve_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .unwrap_or_else(|_| path.to_owned())
    };
    if let Ok(canonical) = absolute.canonicalize() {
        return canonical;
    }

    let mut ancestor = absolute.as_path();
    let mut remainder = PathBuf::new();
    while let Some(parent) = ancestor.parent() {
        if ancestor.exists()
            && let Ok(canonical) = ancestor.canonicalize()
        {
            return canonical.join(remainder);
        }
        let Some(name) = ancestor.file_name() else {
            break;
        };
        remainder = PathBuf::from(name).join(remainder);
        ancestor = parent;
    }
    normalize_path(&absolute)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn parse_worktrees(output: &str) -> Vec<WorktreeEntry> {
    let mut entries = Vec::new();
    let mut current: Option<WorktreeEntry> = None;

    let flush = |current: &mut Option<WorktreeEntry>, entries: &mut Vec<WorktreeEntry>| {
        if let Some(entry) = current.take() {
            entries.push(entry);
        }
    };
    for line in output.lines().map(|line| line.trim_end_matches('\r')) {
        match line.strip_prefix("worktree ") {
            Some(path) => {
                flush(&mut current, &mut entries);
                current = Some(WorktreeEntry {
                    path: PathBuf::from(path),
                    branch: String::new(),
                    head: String::new(),
                    detached: false,
                    bare: false,
                    main: entries.is_empty(),
                });
            }
            None => {
                let Some(entry) = current.as_mut() else {
                    continue;
                };
                if let Some(head) = line.strip_prefix("HEAD ") {
                    entry.head = head.to_owned();
                } else if let Some(branch) = line.strip_prefix("branch refs/heads/") {
                    entry.branch = branch.to_owned();
                } else if line == "detached" {
                    entry.detached = true;
                } else if line == "bare" {
                    entry.bare = true;
                }
            }
        }
    }
    flush(&mut current, &mut entries);
    entries
}
