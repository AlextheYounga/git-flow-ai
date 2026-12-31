mod calls;
mod sessions;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags};

use crate::git::Repo;

use super::{CommitInfo, PromptRecord, redact};
use calls::{
    ShellCall, command_may_create_commit, load_shell_calls, part_output_contains,
    previous_commit_call_start,
};
use sessions::{
    load_sessions, project_ids, root_session_id, session_user_messages, worktree_paths,
};

const BUSY_TIMEOUT: Duration = Duration::from_millis(1500);
const CLOCK_TOLERANCE_MS: i64 = 1_000;

struct MatchedCommit {
    commit: CommitInfo,
    cutoff_ms: i64,
}

/// Derive prompt records for the given commits from OpenCode's local SQLite
/// database. Returns only commits that have at least one user prompt in their
/// window; commits that could not be matched are simply absent.
pub(crate) fn derive(
    repo: &Repo,
    commits: &[CommitInfo],
) -> Result<BTreeMap<String, Vec<PromptRecord>>, String> {
    if commits.is_empty() {
        return Ok(BTreeMap::new());
    }
    let Some(path) = database_path() else {
        return Ok(BTreeMap::new());
    };
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let connection = open_read_only(&path)?;
    if !has_required_tables(&connection) {
        return Ok(BTreeMap::new());
    }
    derive_from_connection(repo, &connection, commits)
}

fn database_path() -> Option<PathBuf> {
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(
            PathBuf::from(data_home)
                .join("opencode")
                .join("opencode.db"),
        );
    }
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    let home = PathBuf::from(home);
    let candidates = [
        home.join(".local/share/opencode/opencode.db"),
        home.join("Library/Application Support/opencode/opencode.db"),
    ];
    candidates
        .iter()
        .find(|candidate| candidate.is_file())
        .cloned()
        .or_else(|| candidates.into_iter().next())
}

fn open_read_only(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(path, flags)
        .map_err(|error| format!("open OpenCode database: {error}"))?;
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(|error| format!("configure OpenCode database timeout: {error}"))?;
    // Connection-local guard: this connection can never write to, migrate, or
    // checkpoint OpenCode's database.
    connection
        .execute_batch("PRAGMA query_only = ON;")
        .map_err(|error| format!("configure OpenCode database read-only mode: {error}"))?;
    Ok(connection)
}

fn has_required_tables(connection: &Connection) -> bool {
    ["session_v2", "session_message", "session_part"]
        .into_iter()
        .all(|table| {
            connection
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |_| Ok(()),
                )
                .is_ok()
        })
}

fn derive_from_connection(
    repo: &Repo,
    connection: &Connection,
    commits: &[CommitInfo],
) -> Result<BTreeMap<String, Vec<PromptRecord>>, String> {
    let worktrees = worktree_paths(repo);
    if worktrees.is_empty() {
        return Ok(BTreeMap::new());
    }
    let project_ids = project_ids(connection, &worktrees);
    let sessions = load_sessions(connection, &project_ids, &worktrees);
    if sessions.is_empty() {
        return Ok(BTreeMap::new());
    }

    let min_commit_ms = commits
        .iter()
        .map(|commit| commit.time.saturating_mul(1000))
        .min()
        .unwrap_or(0)
        - CLOCK_TOLERANCE_MS;
    let max_commit_ms = commits
        .iter()
        .map(|commit| commit.time.saturating_mul(1000))
        .max()
        .unwrap_or(0)
        + CLOCK_TOLERANCE_MS;

    let session_ids: Vec<&String> = sessions.keys().collect();
    let calls = load_shell_calls(
        connection,
        &session_ids,
        &sessions,
        &worktrees,
        min_commit_ms,
        max_commit_ms,
    );

    let root_of: BTreeMap<String, String> = sessions
        .keys()
        .map(|id| (id.clone(), root_session_id(&sessions, id)))
        .collect();

    let mut commit_call_starts: BTreeMap<String, std::collections::BTreeSet<i64>> = BTreeMap::new();
    for call in &calls {
        if command_may_create_commit(&call.command) {
            let root = root_of
                .get(&call.session_id)
                .cloned()
                .unwrap_or_else(|| call.session_id.clone());
            commit_call_starts
                .entry(root)
                .or_default()
                .insert(call.start_ms);
        }
    }

    let mut matched_by_session: BTreeMap<String, Vec<MatchedCommit>> = BTreeMap::new();
    for commit in commits {
        let commit_ms = commit.time.saturating_mul(1000);
        let candidates: Vec<&ShellCall> = calls
            .iter()
            .filter(|call| {
                call.succeeded
                    && call.start_ms <= commit_ms + CLOCK_TOLERANCE_MS
                    && call.end_ms >= commit_ms
            })
            .collect();
        // Exact output evidence (the commit's abbreviated id printed by git)
        // disambiguates overlapping tool calls; otherwise prefer the earliest
        // command that may have created a commit.
        let output_matches: Vec<&ShellCall> = candidates
            .iter()
            .filter(|call| {
                part_output_contains(connection, call, &commit.short_id).unwrap_or(false)
            })
            .copied()
            .collect();
        let matched = output_matches
            .iter()
            .filter(|call| command_may_create_commit(&call.command))
            .min_by_key(|call| call.start_ms)
            .copied()
            .or_else(|| {
                output_matches
                    .iter()
                    .min_by_key(|call| call.start_ms)
                    .copied()
            })
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|call| command_may_create_commit(&call.command))
                    .min_by_key(|call| call.start_ms)
                    .copied()
            });
        let Some(call) = matched else {
            continue;
        };
        let root = root_of
            .get(&call.session_id)
            .cloned()
            .unwrap_or_else(|| call.session_id.clone());
        commit_call_starts
            .entry(root.clone())
            .or_default()
            .insert(call.start_ms);
        matched_by_session
            .entry(root)
            .or_default()
            .push(MatchedCommit {
                commit: commit.clone(),
                cutoff_ms: call.start_ms,
            });
    }

    // A commit's prompt window starts after the previous commit-producing call
    // in its session; that call may predate the queried commit window.
    for (root_session, matched) in &matched_by_session {
        let Some(earliest) = matched.iter().map(|entry| entry.cutoff_ms).min() else {
            continue;
        };
        let session_ids: Vec<&String> = root_of
            .iter()
            .filter(|(_, root)| *root == root_session)
            .map(|(id, _)| id)
            .collect();
        if let Some(previous) =
            previous_commit_call_start(connection, &session_ids, &sessions, &worktrees, earliest)
        {
            commit_call_starts
                .entry(root_session.clone())
                .or_default()
                .insert(previous);
        }
    }

    let mut result = BTreeMap::new();
    for (root_session, mut matched) in matched_by_session {
        matched.sort_by(|left, right| {
            left.cutoff_ms
                .cmp(&right.cutoff_ms)
                .then_with(|| left.commit.time.cmp(&right.commit.time))
                .then_with(|| left.commit.id.cmp(&right.commit.id))
        });
        let messages = session_user_messages(connection, &root_session);
        let call_starts = commit_call_starts.remove(&root_session).unwrap_or_default();
        for entry in matched {
            let previous_cutoff = call_starts.range(..entry.cutoff_ms).next_back().copied();
            let prompts: Vec<PromptRecord> = messages
                .iter()
                .filter(|(time, _, _)| {
                    *time > previous_cutoff.unwrap_or(i64::MIN) && *time <= entry.cutoff_ms
                })
                .map(|(time, message_id, text)| PromptRecord {
                    harness: "opencode".to_owned(),
                    session_id: root_session.clone(),
                    message_id: message_id.clone(),
                    time: *time,
                    text: redact(text),
                })
                .collect();
            if !prompts.is_empty() {
                result.insert(entry.commit.id, prompts);
            }
        }
    }
    Ok(result)
}
