use std::{collections::BTreeMap, fs, io::ErrorKind, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::git::Repo;

const STATE_DIRECTORY: &str = "gitflow/state";
const STATE_FILE: &str = "merge.json";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct MergeState {
    pub action: String,
    pub branch_type: String,
    pub branch_name: String,
    pub current_step: String,
    pub parent_branch: String,
    pub merge_strategy: String,
    pub full_branch_name: String,
    pub note_anchor: String,
    pub note_destination: String,
    pub prompt_commits: Vec<String>,
    pub authorship_commits: Vec<String>,
    pub message_commits: Vec<String>,
    pub no_fast_forward: bool,
    pub require_fast_forward: bool,
    pub preserve_merges: bool,
    pub child_branches: Vec<String>,
    pub updated_branches: Vec<String>,
    pub current_child_branch: String,
    pub child_strategies: BTreeMap<String, String>,
    pub squash_message: String,
    pub merge_message: String,
    pub update_message: String,
    pub should_tag: bool,
    pub tag_name: String,
    pub tag_message: String,
    pub tag_message_file: String,
    pub should_sign: bool,
    pub signing_key: String,
    pub keep_local: bool,
    pub keep_remote: bool,
    pub keep_worktree: bool,
    pub force_worktree: bool,
    pub push_branches: bool,
    pub push_tag: bool,
}

pub(crate) fn load(repo: &Repo) -> Result<Option<MergeState>, String> {
    let path = state_path(repo);
    let contents = match fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("could not read merge state: {error}")),
    };
    serde_json::from_slice(&contents).map(Some).map_err(|error| format!("could not parse merge state: {error}"))
}

pub(crate) fn save(repo: &Repo, state: &MergeState) -> Result<(), String> {
    let path = state_path(repo);
    let directory = path.parent().ok_or_else(|| "merge-state path has no parent directory".to_owned())?;
    fs::create_dir_all(directory).map_err(|error| format!("could not create merge-state directory: {error}"))?;
    let contents = serde_json::to_vec(state).map_err(|error| format!("could not encode merge state: {error}"))?;
    fs::write(path, contents).map_err(|error| format!("could not save merge state: {error}"))
}

pub(crate) fn clear(repo: &Repo) -> Result<(), String> {
    match fs::remove_file(state_path(repo)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("could not remove merge state: {error}")),
    }
}

fn state_path(repo: &Repo) -> PathBuf {
    repo.git_dir().join(STATE_DIRECTORY).join(STATE_FILE)
}
