use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::git::Repo;

const STATE_DIRECTORY: &str = "gitflow/state";
const ANCHORS_FILE: &str = "note-anchors.json";
const LOCK_FILE: &str = "note-anchors.lock";

#[derive(Default, Deserialize, Serialize)]
struct AnchorState {
    #[serde(default)]
    branches: BTreeMap<String, String>,
}

pub(crate) fn lookup(repo: &Repo, branch: &str) -> Result<Option<String>, String> {
    let state = load(repo)?;
    Ok(state.branches.get(branch).cloned())
}

pub(crate) fn record(repo: &Repo, branch: &str, anchor: &str) -> Result<(), String> {
    if branch.is_empty() || anchor.is_empty() {
        return Ok(());
    }
    update(repo, |state| {
        state.branches.insert(branch.to_owned(), anchor.to_owned());
        Ok(())
    })
}

pub(crate) fn remove(repo: &Repo, branch: &str) -> Result<(), String> {
    update(repo, |state| {
        state.branches.remove(branch);
        Ok(())
    })
}

pub(crate) fn rename(repo: &Repo, old_branch: &str, new_branch: &str, anchor: Option<&str>) -> Result<(), String> {
    update(repo, |state| {
        state.branches.remove(old_branch);
        if let Some(anchor) = anchor.filter(|anchor| !anchor.is_empty()) {
            state.branches.insert(new_branch.to_owned(), anchor.to_owned());
        }
        Ok(())
    })
}

fn load(repo: &Repo) -> Result<AnchorState, String> {
    let path = state_path(repo)?;
    let contents = match fs::read(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(AnchorState::default()),
        Err(error) => return Err(format!("read note anchor state {}: {error}", path.display())),
    };
    serde_json::from_slice(&contents).map_err(|error| format!("parse note anchor state {}: {error}", path.display()))
}

fn update(repo: &Repo, mutate: impl FnOnce(&mut AnchorState) -> Result<(), String>) -> Result<(), String> {
    let directory = state_directory(repo)?;
    fs::create_dir_all(&directory)
        .map_err(|error| format!("create note anchor state directory {}: {error}", directory.display()))?;
    let lock_path = directory.join(LOCK_FILE);
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|error| format!("open note anchor lock {}: {error}", lock_path.display()))?;
    File::lock(&lock).map_err(|error| format!("lock note anchor state: {error}"))?;
    let result = update_locked(repo, mutate);
    let _ = File::unlock(&lock);
    result
}

fn update_locked(repo: &Repo, mutate: impl FnOnce(&mut AnchorState) -> Result<(), String>) -> Result<(), String> {
    let path = state_path(repo)?;
    let mut state = load(repo)?;
    mutate(&mut state)?;
    if state.branches.is_empty() {
        return match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("remove note anchor state {}: {error}", path.display())),
        };
    }
    let contents = serde_json::to_vec_pretty(&state).map_err(|error| format!("encode note anchor state: {error}"))?;
    write_atomically(&path, &contents)
}

fn write_atomically(path: &Path, contents: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temporary, contents)
        .map_err(|error| format!("write note anchor state {}: {error}", temporary.display()))?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("replace note anchor state {}: {error}", path.display())
    })
}

fn state_directory(repo: &Repo) -> Result<PathBuf, String> {
    Ok(repo.common_git_dir()?.join(STATE_DIRECTORY))
}

fn state_path(repo: &Repo) -> Result<PathBuf, String> {
    Ok(state_directory(repo)?.join(ANCHORS_FILE))
}
