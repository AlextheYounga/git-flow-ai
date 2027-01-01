pub(crate) mod redact;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    config,
    git::{self, ConfigScope, Repo},
    opencode,
    provenance::{self, CommitInfo, ProvenanceRecord},
};

pub(crate) const PROMPT_NOTES_REF: &str = "refs/notes/prompts";
const DISPLAY_LIMIT_BYTES: usize = 4 * 1024;
const DISPLAY_TRUNCATION_SUFFIX: &str = "… [truncated]";
const CONFIG_KEY: &str = "gitflow.prompts.enabled";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct PromptRecord {
    pub harness: String,
    pub session_id: String,
    pub message_id: String,
    pub time: i64,
    pub text: String,
}

impl ProvenanceRecord for PromptRecord {
    fn record_key(&self) -> &str {
        &self.message_id
    }

    fn record_time(&self) -> i64 {
        self.time
    }
}

pub(crate) fn prompts_enabled(repo: &Repo) -> bool {
    let default = git::read_config(repo.work_tree(), CONFIG_KEY, &ConfigScope::Default).ok().flatten();
    let configured = default.or_else(|| {
        let shared_path = repo.work_tree().join(".gitflow");
        if shared_path.is_file() {
            git::read_config(repo.work_tree(), CONFIG_KEY, &ConfigScope::File(shared_path)).ok().flatten()
        } else {
            None
        }
    });
    configured.is_none_or(|value| config::parse_bool(&value))
}

/// Records prompts for every commit in `parent..branch` that has no prompt
/// note yet, and returns the commits that now carry prompt records.
/// Fail-open: any lookup or storage error yields an empty result.
pub(crate) fn capture_branch(repo: &Repo, parent: &str, branch: &str) -> Vec<String> {
    if !prompts_enabled(repo) {
        return Vec::new();
    }
    let range = format!("{parent}..{branch}");
    let Ok(commits) = provenance::list_commits(repo, &range) else {
        return Vec::new();
    };
    capture_commits(repo, &commits).unwrap_or_default()
}

fn capture_commits(repo: &Repo, commits: &[CommitInfo]) -> Result<Vec<String>, String> {
    let mut present = BTreeSet::new();
    let mut missing = Vec::new();
    for commit in commits {
        let records = provenance::read_records::<PromptRecord>(repo, PROMPT_NOTES_REF, &commit.id)?;
        if records.is_empty() {
            missing.push(commit.clone());
        } else {
            present.insert(commit.id.clone());
        }
    }
    if !missing.is_empty() {
        let derived = opencode::derive(repo, &missing, true, false).unwrap_or_default();
        for commit in &missing {
            let Some(entry) = derived.get(&commit.id) else {
                continue;
            };
            if entry.prompts.is_empty() {
                continue;
            }
            if provenance::persist_records(repo, PROMPT_NOTES_REF, &commit.id, &entry.prompts).is_ok() {
                present.insert(commit.id.clone());
            }
        }
    }
    Ok(commits.iter().filter(|commit| present.contains(&commit.id)).map(|commit| commit.id.clone()).collect())
}

/// Read existing prompt records for the given commits, deriving and persisting
/// missing ones from OpenCode when prompt recording is enabled. Never fails a
/// caller because OpenCode or the notes ref is unavailable.
pub(crate) fn prompts_for_commits(repo: &Repo, commits: &[CommitInfo]) -> BTreeMap<String, Vec<PromptRecord>> {
    let mut result = BTreeMap::new();
    let mut missing = Vec::new();
    for commit in commits {
        match provenance::read_records::<PromptRecord>(repo, PROMPT_NOTES_REF, &commit.id) {
            Ok(records) if !records.is_empty() => {
                result.insert(commit.id.clone(), records);
            }
            _ => missing.push(commit.clone()),
        }
    }
    if missing.is_empty() || !prompts_enabled(repo) {
        return result;
    }
    let derived = opencode::derive(repo, &missing, true, false).unwrap_or_default();
    for commit in &missing {
        let Some(entry) = derived.get(&commit.id) else {
            continue;
        };
        if entry.prompts.is_empty() {
            continue;
        }
        if provenance::persist_records(repo, PROMPT_NOTES_REF, &commit.id, &entry.prompts).is_ok() {
            result.insert(commit.id.clone(), entry.prompts.clone());
        }
    }
    result
}

/// Copy the union of prompt records from `sources` onto `destination`,
/// deduplicating by message id.
pub(crate) fn consolidate_onto(repo: &Repo, destination: &str, sources: &[String]) -> Result<bool, String> {
    provenance::consolidate_onto::<PromptRecord>(repo, PROMPT_NOTES_REF, destination, sources)
}

/// Map prompt notes from pre-rebase commits to their rebased counterparts.
/// Commits are matched by patch id first; commits whose content changed while
/// resolving rebase conflicts fall back to matching by subject. Returns the
/// number of rebased commits that received prompts.
pub(crate) fn map_rebased(repo: &Repo, old_commits: &[String], parent: &str, branch: &str) -> Result<usize, String> {
    provenance::map_rebased::<PromptRecord>(repo, PROMPT_NOTES_REF, old_commits, parent, branch)
}

/// Bound prompt text for display, truncating on a UTF-8 character boundary.
pub(crate) fn display_text(text: &str, full: bool) -> String {
    if full || text.len() <= DISPLAY_LIMIT_BYTES {
        return text.to_owned();
    }
    let limit = DISPLAY_LIMIT_BYTES.saturating_sub(DISPLAY_TRUNCATION_SUFFIX.len());
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut displayed = String::with_capacity(end + DISPLAY_TRUNCATION_SUFFIX.len());
    displayed.push_str(&text[..end]);
    displayed.push_str(DISPLAY_TRUNCATION_SUFFIX);
    displayed
}
