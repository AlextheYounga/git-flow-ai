mod opencode;
mod redact;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    config,
    git::{self, ConfigScope, Repo},
};

use redact::redact;

const PROMPT_NOTES_REF: &str = "refs/notes/prompts";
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

#[derive(Clone, Debug)]
pub(crate) struct CommitInfo {
    pub id: String,
    pub short_id: String,
    pub time: i64,
    pub subject: String,
}

fn prompts_enabled(repo: &Repo) -> bool {
    let default = git::read_config(repo.work_tree(), CONFIG_KEY, &ConfigScope::Default)
        .ok()
        .flatten();
    let configured = default.or_else(|| {
        let shared_path = repo.work_tree().join(".gitflow");
        if shared_path.is_file() {
            git::read_config(
                repo.work_tree(),
                CONFIG_KEY,
                &ConfigScope::File(shared_path),
            )
            .ok()
            .flatten()
        } else {
            None
        }
    });
    configured.is_none_or(|value| config::parse_bool(&value))
}

fn is_note_anchor_subject(subject: &str) -> bool {
    subject.starts_with("docs(git): note anchor for branch ")
        || (subject.starts_with("docs(note): branch ") && subject.ends_with(" initial commit"))
}

/// Parse JSONL prompt records, ignoring blank or unrecognised lines and
/// keeping the first record for each message id.
fn parse_records(text: &str) -> Vec<PromptRecord> {
    let mut seen = BTreeSet::new();
    let mut records = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<PromptRecord>(line) else {
            continue;
        };
        if seen.insert(record.message_id.clone()) {
            records.push(record);
        }
    }
    records
}

fn encode_records(records: &[PromptRecord]) -> Result<String, String> {
    let mut encoded = String::new();
    for record in records {
        let line = serde_json::to_string(record)
            .map_err(|error| format!("could not encode prompt record: {error}"))?;
        encoded.push_str(&line);
        encoded.push('\n');
    }
    Ok(encoded)
}

fn merge_records(existing: &[PromptRecord], incoming: &[PromptRecord]) -> Vec<PromptRecord> {
    let mut merged = BTreeMap::new();
    for record in existing.iter().chain(incoming) {
        merged
            .entry(record.message_id.clone())
            .or_insert_with(|| record.clone());
    }
    let mut records: Vec<_> = merged.into_values().collect();
    records.sort_by(|left, right| {
        left.time
            .cmp(&right.time)
            .then_with(|| left.message_id.cmp(&right.message_id))
    });
    records
}

fn read_records(repo: &Repo, commit: &str) -> Result<Vec<PromptRecord>, String> {
    let text = repo.read_note(PROMPT_NOTES_REF, commit)?;
    Ok(text.as_deref().map(parse_records).unwrap_or_default())
}

fn persist_records(repo: &Repo, commit: &str, incoming: &[PromptRecord]) -> Result<bool, String> {
    if incoming.is_empty() {
        return Ok(false);
    }
    let existing_text = repo.read_note(PROMPT_NOTES_REF, commit)?;
    let existing = existing_text
        .as_deref()
        .map(parse_records)
        .unwrap_or_default();
    let merged = merge_records(&existing, incoming);
    let encoded = encode_records(&merged)?;
    if existing_text.as_deref() == Some(encoded.as_str()) {
        return Ok(false);
    }
    repo.write_note(PROMPT_NOTES_REF, commit, &encoded)?;
    Ok(true)
}

fn list_commits(repo: &Repo, range: &str) -> Result<Vec<CommitInfo>, String> {
    let output = repo.output([
        "log",
        "--reverse",
        "--topo-order",
        "--format=%H%x00%h%x00%ct%x00%s",
        range,
        "--",
    ])?;
    if !output.status.success() {
        return Err(format!(
            "list commits in {range}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let id = fields.next()?;
            let short_id = fields.next()?;
            let time = fields.next()?.parse::<i64>().ok()?;
            let subject = fields.next().unwrap_or_default();
            Some(CommitInfo {
                id: id.to_owned(),
                short_id: short_id.to_owned(),
                time,
                subject: subject.to_owned(),
            })
        })
        .collect())
}

/// Records prompts for every commit in `parent..branch` that has no prompt
/// note yet, and returns the commits that now carry prompt records.
/// Fail-open: any lookup or storage error yields an empty result.
pub(crate) fn capture_branch(repo: &Repo, parent: &str, branch: &str) -> Vec<String> {
    if !prompts_enabled(repo) {
        return Vec::new();
    }
    let range = format!("{parent}..{branch}");
    let Ok(commits) = list_commits(repo, &range) else {
        return Vec::new();
    };
    let commits: Vec<CommitInfo> = commits
        .into_iter()
        .filter(|commit| !is_note_anchor_subject(&commit.subject))
        .collect();
    capture_commits(repo, &commits).unwrap_or_default()
}

fn capture_commits(repo: &Repo, commits: &[CommitInfo]) -> Result<Vec<String>, String> {
    let mut present = BTreeSet::new();
    let mut missing = Vec::new();
    for commit in commits {
        let records = read_records(repo, &commit.id)?;
        if records.is_empty() {
            missing.push(commit.clone());
        } else {
            present.insert(commit.id.clone());
        }
    }
    if !missing.is_empty() {
        let derived = opencode::derive(repo, &missing).unwrap_or_default();
        for commit in &missing {
            let Some(records) = derived.get(&commit.id) else {
                continue;
            };
            if records.is_empty() {
                continue;
            }
            if persist_records(repo, &commit.id, records).is_ok() {
                present.insert(commit.id.clone());
            }
        }
    }
    Ok(commits
        .iter()
        .filter(|commit| present.contains(&commit.id))
        .map(|commit| commit.id.clone())
        .collect())
}

/// Read existing prompt records for the given commits, deriving and persisting
/// missing ones from OpenCode when prompt recording is enabled. Never fails a
/// caller because OpenCode or the notes ref is unavailable.
pub(crate) fn prompts_for_commits(
    repo: &Repo,
    commits: &[CommitInfo],
) -> BTreeMap<String, Vec<PromptRecord>> {
    let mut result = BTreeMap::new();
    let mut missing = Vec::new();
    for commit in commits {
        match read_records(repo, &commit.id) {
            Ok(records) if !records.is_empty() => {
                result.insert(commit.id.clone(), records);
            }
            _ if is_note_anchor_subject(&commit.subject) => {}
            _ => missing.push(commit.clone()),
        }
    }
    if missing.is_empty() || !prompts_enabled(repo) {
        return result;
    }
    let derived = opencode::derive(repo, &missing).unwrap_or_default();
    for commit in &missing {
        let Some(records) = derived.get(&commit.id) else {
            continue;
        };
        if records.is_empty() {
            continue;
        }
        if persist_records(repo, &commit.id, records).is_ok() {
            result.insert(commit.id.clone(), records.clone());
        }
    }
    result
}

/// Copy the union of prompt records from `sources` onto `destination`,
/// deduplicating by message id.
pub(crate) fn consolidate_onto(
    repo: &Repo,
    destination: &str,
    sources: &[String],
) -> Result<bool, String> {
    let mut incoming = Vec::new();
    for source in sources {
        if source == destination {
            continue;
        }
        incoming.extend(read_records(repo, source)?);
    }
    persist_records(repo, destination, &incoming)
}

struct CapturedCommit {
    patch_id: Option<String>,
    subject: String,
    records: Vec<PromptRecord>,
}

/// Map prompt notes from pre-rebase commits to their rebased counterparts.
/// Commits are matched by patch id first; commits whose content changed while
/// resolving rebase conflicts fall back to matching by subject. Returns the
/// number of rebased commits that received prompts.
pub(crate) fn map_rebased(
    repo: &Repo,
    old_commits: &[String],
    parent: &str,
    branch: &str,
) -> Result<usize, String> {
    if old_commits.is_empty() {
        return Ok(0);
    }
    let mut remaining_old = Vec::new();
    for old in old_commits {
        let records = read_records(repo, old)?;
        if records.is_empty() {
            continue;
        }
        remaining_old.push(CapturedCommit {
            patch_id: patch_id(repo, old).ok().flatten(),
            subject: commit_subject(repo, old),
            records,
        });
    }
    if remaining_old.is_empty() {
        return Ok(0);
    }

    let range = format!("{parent}..{branch}");
    let new_commits = list_commits(repo, &range)?;
    let mut mapped = 0;
    let mut unmatched_new = Vec::new();
    for new_commit in new_commits {
        let new_patch_id = patch_id(repo, &new_commit.id).ok().flatten();
        let position = new_patch_id.as_deref().and_then(|new_patch_id| {
            remaining_old
                .iter()
                .position(|old| old.patch_id.as_deref() == Some(new_patch_id))
        });
        match position {
            Some(position) => {
                let old = remaining_old.remove(position);
                persist_records(repo, &new_commit.id, &old.records)?;
                mapped += 1;
            }
            None => unmatched_new.push(new_commit),
        }
    }

    for new_commit in unmatched_new {
        if new_commit.subject.is_empty() {
            continue;
        }
        let position = remaining_old
            .iter()
            .position(|old| old.subject == new_commit.subject);
        if let Some(position) = position {
            let old = remaining_old.remove(position);
            persist_records(repo, &new_commit.id, &old.records)?;
            mapped += 1;
        }
    }
    Ok(mapped)
}

fn commit_subject(repo: &Repo, commit: &str) -> String {
    repo.output(["show", "-s", "--format=%s", commit])
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn patch_id(repo: &Repo, commit: &str) -> Result<Option<String>, String> {
    let diff = repo.output(["diff-tree", "--root", "-p", "--no-color", commit])?;
    if !diff.status.success() {
        return Err(format!(
            "read diff for {commit}: {}",
            String::from_utf8_lossy(&diff.stderr).trim()
        ));
    }
    if diff.stdout.is_empty() {
        return Ok(None);
    }
    let output = repo.output_with_input(["patch-id", "--stable"], &diff.stdout)?;
    if !output.status.success() {
        return Err(format!(
            "compute patch id for {commit}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.split_whitespace().next().unwrap_or_default();
    Ok((!first.is_empty()).then(|| first.to_owned()))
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
