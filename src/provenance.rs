use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
};

use serde::{Serialize, de::DeserializeOwned};

use crate::git::Repo;

#[derive(Clone, Debug)]
pub(crate) struct CommitInfo {
    pub id: String,
    pub short_id: String,
    pub time: i64,
    pub subject: String,
}

pub(crate) trait ProvenanceRecord: Clone + Serialize + DeserializeOwned {
    fn record_key(&self) -> &str;
    fn record_time(&self) -> i64;
}

/// Parse JSONL provenance records, ignoring blank or unrecognised lines and
/// keeping the first record for each key.
pub(crate) fn parse_records<T: ProvenanceRecord>(text: &str) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let mut records = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<T>(line) else {
            continue;
        };
        if seen.insert(record.record_key().to_owned()) {
            records.push(record);
        }
    }
    records
}

pub(crate) fn encode_records<T: Serialize>(records: &[T]) -> Result<String, String> {
    let mut encoded = String::new();
    for record in records {
        let line = serde_json::to_string(record).map_err(|error| format!("could not encode record: {error}"))?;
        encoded.push_str(&line);
        encoded.push('\n');
    }
    Ok(encoded)
}

fn merge_records<T: ProvenanceRecord>(existing: &[T], incoming: &[T]) -> Vec<T> {
    let mut merged = BTreeMap::new();
    for record in existing.iter().chain(incoming) {
        merged.entry(record.record_key().to_owned()).or_insert_with(|| record.clone());
    }
    let mut records: Vec<_> = merged.into_values().collect();
    records.sort_by(|left, right| {
        left.record_time().cmp(&right.record_time()).then_with(|| left.record_key().cmp(right.record_key()))
    });
    records
}

pub(crate) fn read_records<T: ProvenanceRecord>(repo: &Repo, notes_ref: &str, commit: &str) -> Result<Vec<T>, String> {
    let text = repo.read_note(notes_ref, commit)?;
    Ok(text.as_deref().map_or_default(parse_records))
}

fn provenance_lock(repo: &Repo) -> Result<File, String> {
    let directory = repo.common_git_dir()?.join("gitflow");
    fs::create_dir_all(&directory).map_err(|error| format!("create provenance lock directory: {error}"))?;
    let path = directory.join("provenance.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| format!("open provenance lock {}: {error}", path.display()))?;
    File::lock(&file).map_err(|error| format!("lock provenance notes: {error}"))?;
    Ok(file)
}

pub(crate) fn persist_records<T: ProvenanceRecord>(
    repo: &Repo,
    notes_ref: &str,
    commit: &str,
    incoming: &[T],
) -> Result<bool, String> {
    if incoming.is_empty() {
        return Ok(false);
    }
    // Concurrent worktrees share the same notes ref, so serialize the
    // read-merge-write of the note tree. This lock is independent from the
    // coordination messages lock to avoid lock-order cycles.
    let lock = provenance_lock(repo)?;
    let result = persist_records_locked(repo, notes_ref, commit, incoming);
    let _ = File::unlock(&lock);
    result
}

fn persist_records_locked<T: ProvenanceRecord>(
    repo: &Repo,
    notes_ref: &str,
    commit: &str,
    incoming: &[T],
) -> Result<bool, String> {
    let existing_text = repo.read_note(notes_ref, commit)?;
    let existing = existing_text.as_deref().map_or_default(parse_records);
    let merged = merge_records(&existing, incoming);
    let encoded = encode_records(&merged)?;
    if existing_text.as_deref() == Some(encoded.as_str()) {
        return Ok(false);
    }
    repo.write_note(notes_ref, commit, &encoded)?;
    Ok(true)
}

pub(crate) fn list_commits(repo: &Repo, range: &str) -> Result<Vec<CommitInfo>, String> {
    let output = repo.output(["log", "--reverse", "--topo-order", "--format=%H%x00%h%x00%ct%x00%s", range, "--"])?;
    if !output.status.success() {
        return Err(format!("list commits in {range}: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let id = fields.next()?;
            let short_id = fields.next()?;
            let time = fields.next()?.parse::<i64>().ok()?;
            let subject = fields.next().unwrap_or_default();
            Some(CommitInfo { id: id.to_owned(), short_id: short_id.to_owned(), time, subject: subject.to_owned() })
        })
        .collect())
}

pub(crate) fn commit_message(repo: &Repo, commit: &str) -> Result<String, String> {
    let output = repo.output(["show", "-s", "--format=%B", commit])?;
    if !output.status.success() {
        return Err(format!("read commit message for {commit}: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Copy the union of provenance records from `sources` onto `destination`,
/// deduplicating by record key.
pub(crate) fn consolidate_onto<T: ProvenanceRecord>(
    repo: &Repo,
    notes_ref: &str,
    destination: &str,
    sources: &[String],
) -> Result<bool, String> {
    let mut incoming = Vec::new();
    for source in sources {
        if source == destination {
            continue;
        }
        incoming.extend(read_records::<T>(repo, notes_ref, source)?);
    }
    persist_records(repo, notes_ref, destination, &incoming)
}

struct CapturedCommit<T: ProvenanceRecord> {
    patch_id: Option<String>,
    subject: String,
    records: Vec<T>,
}

/// Map provenance notes from pre-rebase commits to their rebased counterparts.
/// Commits are matched by patch id first; commits whose content changed while
/// resolving rebase conflicts fall back to matching by subject. Returns the
/// number of rebased commits that received records.
pub(crate) fn map_rebased<T: ProvenanceRecord>(
    repo: &Repo,
    notes_ref: &str,
    old_commits: &[String],
    parent: &str,
    branch: &str,
) -> Result<usize, String> {
    if old_commits.is_empty() {
        return Ok(0);
    }
    let mut remaining_old = Vec::new();
    for old in old_commits {
        let records = read_records::<T>(repo, notes_ref, old)?;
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
            remaining_old.iter().position(|old| old.patch_id.as_deref() == Some(new_patch_id))
        });
        match position {
            Some(position) => {
                let old = remaining_old.remove(position);
                persist_records(repo, notes_ref, &new_commit.id, &old.records)?;
                mapped += 1;
            }
            None => unmatched_new.push(new_commit),
        }
    }

    for new_commit in unmatched_new {
        if new_commit.subject.is_empty() {
            continue;
        }
        let position = remaining_old.iter().position(|old| old.subject == new_commit.subject);
        if let Some(position) = position {
            let old = remaining_old.remove(position);
            persist_records(repo, notes_ref, &new_commit.id, &old.records)?;
            mapped += 1;
        }
    }
    Ok(mapped)
}

fn commit_subject(repo: &Repo, commit: &str) -> String {
    repo.output(["show", "-s", "--format=%s", commit])
        .ok()
        .filter(|output| output.status.success())
        .map_or_default(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn patch_id(repo: &Repo, commit: &str) -> Result<Option<String>, String> {
    let diff = repo.output(["diff-tree", "--root", "-p", "--no-color", commit])?;
    if !diff.status.success() {
        return Err(format!("read diff for {commit}: {}", String::from_utf8_lossy(&diff.stderr).trim()));
    }
    if diff.stdout.is_empty() {
        return Ok(None);
    }
    let output = repo.output_with_input(["patch-id", "--stable"], &diff.stdout)?;
    if !output.status.success() {
        return Err(format!("compute patch id for {commit}: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.split_whitespace().next().unwrap_or_default();
    Ok((!first.is_empty()).then(|| first.to_owned()))
}
