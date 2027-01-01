use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use crate::git::Repo;

/// Canonical paths of every worktree belonging to the repository, including
/// the checkout that owns the repository. Used to validate that harness
/// session stores describe this repository before attributing provenance.
pub(crate) fn worktree_roots(repo: &Repo) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(worktrees) = repo.list_worktrees() {
        for entry in worktrees {
            paths.push(canonical_or_lexical(&entry.path));
        }
    }
    paths.push(canonical_or_lexical(repo.work_tree()));
    paths.sort();
    paths.dedup();
    paths
}

pub(crate) fn path_in_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let path = canonical_or_lexical(path);
    roots.iter().any(|root| path == *root || path.starts_with(root))
}

pub(crate) fn canonical_or_lexical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| normalize_lexical(path))
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::RootDir | Component::Prefix(_) | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}
