use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    slice,
};

use rusqlite::Connection;

use crate::harness::path_in_roots;

use super::{database_path, has_required_tables, open_read_only};

pub(crate) struct OpenCodeActivity {
    pub(crate) session_id: String,
    pub(crate) parent_session_id: Option<String>,
    pub(crate) directory: String,
    pub(crate) workdir: Option<PathBuf>,
    pub(crate) last_activity_at_ms: Option<i64>,
    pub(crate) model: Option<String>,
}

struct Session {
    id: String,
    parent_id: Option<String>,
    directory: String,
    last_activity_at_ms: Option<i64>,
    model: Option<String>,
}

struct SessionLink {
    parent_id: Option<String>,
    activity_at_ms: Option<i64>,
}

impl Session {
    fn activity(&self, workdir: Option<PathBuf>) -> OpenCodeActivity {
        OpenCodeActivity {
            session_id: self.id.clone(),
            parent_session_id: self.parent_id.clone(),
            directory: self.directory.clone(),
            workdir,
            last_activity_at_ms: self.last_activity_at_ms,
            model: self.model.clone(),
        }
    }
}

#[derive(Clone)]
struct ToolEvent {
    workdir: PathBuf,
    at_ms: Option<i64>,
}

const CANDIDATE_SQL: &str = "
WITH RECURSIVE active_sessions(id) AS (
  SELECT session_id FROM session_message WHERE time_created >= ?1 OR time_updated >= ?1
  UNION
  SELECT session_id FROM session_part
  WHERE time_created >= ?1 OR time_updated >= ?1
     OR json_extract(data, '$.time.ran') >= ?1 OR json_extract(data, '$.time.completed') >= ?1
),
session_tree(id) AS (
  SELECT id FROM active_sessions
  UNION
  SELECT child.id FROM session_v2 AS child
  JOIN session_tree AS parent ON child.parent_id = parent.id
)
SELECT s.id, s.parent_id, s.directory FROM session_v2 AS s
WHERE s.id IN (SELECT id FROM session_tree)
ORDER BY s.id";

const CANDIDATE_CREATED_SQL: &str = "
WITH RECURSIVE active_sessions(id) AS (
  SELECT session_id FROM session_message WHERE time_created >= ?1
  UNION
  SELECT session_id FROM session_part
  WHERE time_created >= ?1
     OR json_extract(data, '$.time.ran') >= ?1 OR json_extract(data, '$.time.completed') >= ?1
),
session_tree(id) AS (
  SELECT id FROM active_sessions
  UNION
  SELECT child.id FROM session_v2 AS child
  JOIN session_tree AS parent ON child.parent_id = parent.id
)
SELECT s.id, s.parent_id, s.directory FROM session_v2 AS s
WHERE s.id IN (SELECT id FROM session_tree)
ORDER BY s.id";

const ACTIVITY_SQL: &str = "
SELECT MAX(activity_ms) FROM (
  SELECT time_created AS activity_ms FROM session_message WHERE session_id = ?1
  UNION ALL SELECT time_updated AS activity_ms FROM session_message WHERE session_id = ?1
  UNION ALL SELECT time_created AS activity_ms FROM session_part WHERE session_id = ?1
  UNION ALL SELECT time_updated AS activity_ms FROM session_part WHERE session_id = ?1
  UNION ALL SELECT json_extract(data, '$.time.ran') AS activity_ms FROM session_part WHERE session_id = ?1
  UNION ALL SELECT json_extract(data, '$.time.completed') AS activity_ms FROM session_part WHERE session_id = ?1
)";

const ACTIVITY_CREATED_SQL: &str = "
SELECT MAX(activity_ms) FROM (
  SELECT time_created AS activity_ms FROM session_message WHERE session_id = ?1
  UNION ALL SELECT time_created AS activity_ms FROM session_part WHERE session_id = ?1
  UNION ALL SELECT json_extract(data, '$.time.ran') AS activity_ms FROM session_part WHERE session_id = ?1
  UNION ALL SELECT json_extract(data, '$.time.completed') AS activity_ms FROM session_part WHERE session_id = ?1
)";

const MODEL_SQL: &str = "
SELECT json_extract(data, '$.model.providerID'), json_extract(data, '$.model.id'),
       json_extract(data, '$.model.variant')
FROM session_message
WHERE session_id = ?1 AND type = 'assistant'
ORDER BY time_updated DESC, time_created DESC";

const MODEL_CREATED_SQL: &str = "
SELECT json_extract(data, '$.model.providerID'), json_extract(data, '$.model.id'),
       json_extract(data, '$.model.variant')
FROM session_message
WHERE session_id = ?1 AND type = 'assistant'
ORDER BY time_created DESC";

const TOOL_EVENTS_SQL: &str = "
SELECT time_created, time_updated,
       json_extract(data, '$.time.ran'), json_extract(data, '$.time.completed'),
       COALESCE(json_extract(data, '$.state.input.workdir'), json_extract(data, '$.input.workdir'))
FROM session_part
WHERE session_id = ?1 AND type = 'tool'
  AND (time_created >= ?2 OR time_updated >= ?2
       OR json_extract(data, '$.time.ran') >= ?2 OR json_extract(data, '$.time.completed') >= ?2)
ORDER BY time_created, time_updated";

const TOOL_EVENTS_CREATED_SQL: &str = "
SELECT time_created, NULL, NULL, NULL,
       COALESCE(json_extract(data, '$.state.input.workdir'), json_extract(data, '$.input.workdir'))
FROM session_part
WHERE session_id = ?1 AND type = 'tool'
  AND (time_created >= ?2
       OR json_extract(data, '$.time.ran') >= ?2 OR json_extract(data, '$.time.completed') >= ?2)
ORDER BY time_created";

/// Return recent OpenCode sessions associated with the supplied worktrees.
/// Database and schema failures fail closed; individual optional metadata
/// queries degrade to missing metadata rather than preventing session output.
pub(crate) fn recent_sessions(worktrees: &[PathBuf], cutoff_ms: i64) -> Vec<OpenCodeActivity> {
    if worktrees.is_empty() {
        return Vec::new();
    }
    let Some(path) = database_path() else {
        return Vec::new();
    };
    if !path.is_file() {
        return Vec::new();
    }
    let Ok(connection) = open_read_only(&path) else {
        return Vec::new();
    };
    if !has_required_tables(&connection) {
        return Vec::new();
    }
    let Some(sessions) = load_sessions(&connection, cutoff_ms) else {
        return Vec::new();
    };
    let mut activities = Vec::new();
    for session in sessions {
        let events = load_tool_events(&connection, &session, cutoff_ms);
        activities.extend(activities_for_session(&session, &events, worktrees));
    }
    activities
}

fn load_sessions(connection: &Connection, cutoff_ms: i64) -> Option<Vec<Session>> {
    let rows = candidate_rows(connection, cutoff_ms)?;
    let mut sessions = Vec::new();
    let mut links = BTreeMap::new();
    for (id, parent_id, directory) in rows {
        let last_activity_at_ms = activity_at(connection, &id);
        links.insert(id.clone(), SessionLink { parent_id: parent_id.clone(), activity_at_ms: last_activity_at_ms });
        let model = latest_model(connection, &id);
        sessions.push(Session { id, parent_id, directory, last_activity_at_ms, model });
    }
    for session in &mut sessions {
        if session.last_activity_at_ms.is_none() {
            session.last_activity_at_ms = inherited_activity(session.parent_id.as_deref(), cutoff_ms, &links);
        }
    }
    Some(sessions)
}

fn inherited_activity(parent_id: Option<&str>, cutoff_ms: i64, links: &BTreeMap<String, SessionLink>) -> Option<i64> {
    let mut current = parent_id?;
    for _ in 0..32 {
        let link = links.get(current)?;
        if link.activity_at_ms.is_some_and(|timestamp| timestamp >= cutoff_ms) {
            return link.activity_at_ms;
        }
        current = link.parent_id.as_deref()?;
    }
    None
}

fn candidate_rows(connection: &Connection, cutoff_ms: i64) -> Option<Vec<(String, Option<String>, String)>> {
    match query_candidate_rows(connection, cutoff_ms, CANDIDATE_SQL) {
        Some(rows) => Some(rows),
        None => query_candidate_rows(connection, cutoff_ms, CANDIDATE_CREATED_SQL),
    }
}

fn query_candidate_rows(
    connection: &Connection,
    cutoff_ms: i64,
    sql: &str,
) -> Option<Vec<(String, Option<String>, String)>> {
    let mut statement = connection.prepare(sql).ok()?;
    let rows = statement
        .query_map([cutoff_ms], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, String>(2)?))
        })
        .ok()?;
    rows.collect::<Result<Vec<_>, _>>().ok()
}

fn activity_at(connection: &Connection, session_id: &str) -> Option<i64> {
    match query_activity(connection, session_id, ACTIVITY_SQL) {
        Some(activity) => activity,
        None => query_activity(connection, session_id, ACTIVITY_CREATED_SQL).flatten(),
    }
}

fn query_activity(connection: &Connection, session_id: &str, sql: &str) -> Option<Option<i64>> {
    let activity = connection.query_row(sql, [session_id], |row| row.get::<_, Option<i64>>(0)).ok()?;
    Some(activity)
}

fn latest_model(connection: &Connection, session_id: &str) -> Option<String> {
    match query_model(connection, session_id, MODEL_SQL) {
        Some(model) => model,
        None => query_model(connection, session_id, MODEL_CREATED_SQL).flatten(),
    }
}

fn query_model(connection: &Connection, session_id: &str, sql: &str) -> Option<Option<String>> {
    let mut statement = connection.prepare(sql).ok()?;
    let rows = statement
        .query_map([session_id], |row| {
            Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?))
        })
        .ok()?;
    Some(rows.flatten().find_map(|(provider, model, variant)| format_model(provider, model, variant)))
}

fn format_model(provider: Option<String>, model: Option<String>, _variant: Option<String>) -> Option<String> {
    let provider = provider?.trim().to_owned();
    let model = model?.trim().to_owned();
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    Some(format!("{provider}/{model}"))
}

fn load_tool_events(connection: &Connection, session: &Session, cutoff_ms: i64) -> Vec<ToolEvent> {
    match query_tool_events(connection, session, cutoff_ms, TOOL_EVENTS_SQL) {
        Some(events) => events,
        None => query_tool_events(connection, session, cutoff_ms, TOOL_EVENTS_CREATED_SQL).unwrap_or_default(),
    }
}

fn query_tool_events(connection: &Connection, session: &Session, cutoff_ms: i64, sql: &str) -> Option<Vec<ToolEvent>> {
    let mut statement = connection.prepare(sql).ok()?;
    let rows = statement
        .query_map(rusqlite::params![session.id.as_str(), cutoff_ms], |row| {
            Ok((
                row.get::<_, Option<i64>>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .ok()?;
    let mut events = Vec::new();
    for row in rows {
        let Ok((created_ms, updated_ms, ran_ms, completed_ms, workdir)) = row else {
            continue;
        };
        let Some(workdir) = workdir.filter(|value| !value.trim().is_empty()) else {
            continue;
        };
        events.push(ToolEvent {
            workdir: resolve_workdir(&session.directory, &workdir),
            at_ms: [created_ms, updated_ms, ran_ms, completed_ms].into_iter().flatten().max(),
        });
    }
    Some(events)
}

fn resolve_workdir(directory: &str, workdir: &str) -> PathBuf {
    let workdir = Path::new(workdir);
    if workdir.is_absolute() { workdir.to_path_buf() } else { Path::new(directory).join(workdir) }
}

fn activities_for_session(session: &Session, events: &[ToolEvent], worktrees: &[PathBuf]) -> Vec<OpenCodeActivity> {
    let mut by_worktree: BTreeMap<usize, ToolEvent> = BTreeMap::new();
    for event in events {
        let Some(index) = containing_worktree(&event.workdir, worktrees) else {
            continue;
        };
        by_worktree
            .entry(index)
            .and_modify(|current| {
                if event.at_ms >= current.at_ms {
                    *current = event.clone();
                }
            })
            .or_insert_with(|| event.clone());
    }
    if !by_worktree.is_empty() {
        return by_worktree.into_values().map(|event| session.activity(Some(event.workdir))).collect();
    }

    // With no containing tool event, retain the latest overall workdir. The
    // shared detector applies the session-directory fallback and drops sessions
    // that cannot be mapped to an observed worktree.
    let latest = events.iter().max_by_key(|event| event.at_ms);
    vec![session.activity(latest.map(|event| event.workdir.clone()))]
}

fn containing_worktree(path: &Path, worktrees: &[PathBuf]) -> Option<usize> {
    let mut selected: Option<(usize, usize)> = None;
    for (index, root) in worktrees.iter().enumerate() {
        if !path_in_roots(path, slice::from_ref(root)) {
            continue;
        }
        let depth = root.components().count();
        if selected.is_none_or(|(_, selected_depth)| depth > selected_depth) {
            selected = Some((index, depth));
        }
    }
    selected.map(|(index, _)| index)
}
