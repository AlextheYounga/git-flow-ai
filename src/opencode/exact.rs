use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use rusqlite::Connection;

use super::{
    calls::{ShellCall, load_shell_calls, previous_commit_call_start},
    sessions::{SessionRow, session_user_messages, worktree_paths},
    {ACTIVE_LOOKBACK_MS, CLOCK_TOLERANCE_MS, call_is_active, database_path, has_required_tables, open_read_only},
};
use crate::{
    authorship::AuthorRecord,
    git::Repo,
    harness::path_in_roots,
    prompts::{PromptRecord, redact::redact},
};

pub(crate) struct SessionCapture {
    pub author: Option<AuthorRecord>,
    pub prompts: Vec<PromptRecord>,
}

/// Capture prompt and model provenance for one exact OpenCode session id.
/// The session row must belong to this repository's worktrees, and its shell
/// calls and messages are read only for that exact session id.
pub(crate) fn exact_session_capture(
    repo: &Repo,
    session_id: &str,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> Option<SessionCapture> {
    let path = database_path()?;
    if !path.is_file() {
        return None;
    }
    let connection = open_read_only(&path).ok()?;
    if !has_required_tables(&connection) {
        return None;
    }
    exact_capture_from_connection(repo, &connection, session_id, now_ms, want_prompts, want_author)
}

fn exact_capture_from_connection(
    repo: &Repo,
    connection: &Connection,
    session_id: &str,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> Option<SessionCapture> {
    let worktrees = worktree_paths(repo);
    if worktrees.is_empty() {
        return None;
    }
    let session = connection
        .query_row("SELECT parent_id, directory FROM session_v2 WHERE id = ?1", [session_id], |row| {
            Ok(SessionRow { parent_id: row.get(0)?, directory: row.get(1)? })
        })
        .ok()?;
    if !path_in_roots(Path::new(&session.directory), &worktrees) {
        return None;
    }
    let sessions: BTreeMap<String, SessionRow> = BTreeMap::from([(session_id.to_owned(), session)]);
    let session_ids: Vec<&String> = sessions.keys().collect();
    let calls = load_shell_calls(
        connection,
        &session_ids,
        &sessions,
        &worktrees,
        now_ms.saturating_sub(ACTIVE_LOOKBACK_MS),
        now_ms.saturating_add(CLOCK_TOLERANCE_MS),
    );
    let active = calls
        .iter()
        .filter(|call| {
            super::command_may_create_commit(&call.command)
                && call.start_ms <= now_ms.saturating_add(CLOCK_TOLERANCE_MS)
                && call.start_ms >= now_ms.saturating_sub(ACTIVE_LOOKBACK_MS)
                && call_is_active(call, now_ms)
        })
        .max_by(|left, right| left.start_ms.cmp(&right.start_ms).then_with(|| left.ordinal.cmp(&right.ordinal)));
    let cutoff_ms = active.map_or(now_ms, |call: &ShellCall| call.start_ms);
    let author = if want_author { active.and_then(ShellCall::author_record) } else { None };
    let prompts = if want_prompts && let Some((root, lineage)) = session_lineage(connection, session_id, &worktrees) {
        let lineage_ids: Vec<&String> = lineage.keys().collect();
        let previous = previous_commit_call_start(connection, &lineage_ids, &lineage, &worktrees, cutoff_ms);
        session_user_messages(connection, &root)
            .into_iter()
            .filter(|(time, _, _)| {
                *time > previous.unwrap_or(i64::MIN) && *time <= cutoff_ms.saturating_add(CLOCK_TOLERANCE_MS)
            })
            .map(|(time, message_id, text)| PromptRecord {
                harness: "opencode".to_owned(),
                session_id: root.clone(),
                message_id,
                time,
                text: redact(&text),
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(SessionCapture { author, prompts })
}

fn session_lineage(
    connection: &Connection,
    session_id: &str,
    worktrees: &[PathBuf],
) -> Option<(String, BTreeMap<String, SessionRow>)> {
    let mut current = session_id.to_owned();
    let mut sessions = BTreeMap::new();
    loop {
        if sessions.len() >= 32 || sessions.contains_key(&current) {
            return None;
        }
        let session = connection
            .query_row("SELECT parent_id, directory FROM session_v2 WHERE id = ?1", [&current], |row| {
                Ok(SessionRow { parent_id: row.get(0)?, directory: row.get(1)? })
            })
            .ok()?;
        if !path_in_roots(Path::new(&session.directory), worktrees) {
            return None;
        }
        let parent = session.parent_id.clone();
        sessions.insert(current.clone(), session);
        match parent {
            Some(parent) => current = parent,
            None => return Some((current, sessions)),
        }
    }
}
