use std::{
    env,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{
    agents::RawAgent,
    store::{StoreAgent, directories, jsonl_files, later, read_jsonl, recent_file, string_field, timestamp_ms},
};

pub(super) fn scan(cutoff_seconds: i64) -> Vec<RawAgent> {
    let Some(root) = config_root() else {
        return Vec::new();
    };
    let projects = root.join("projects");
    let mut files = Vec::new();
    for project in directories(&projects) {
        files.extend(
            jsonl_files(&project)
                .into_iter()
                .filter(|path| recent_file(path, cutoff_seconds))
                .map(|path| (path, false)),
        );
        for session_directory in directories(&project) {
            files.extend(
                jsonl_files(&session_directory.join("subagents"))
                    .into_iter()
                    .filter(|path| recent_file(path, cutoff_seconds))
                    .map(|path| (path, true)),
            );
        }
    }
    files.into_iter().filter_map(|(path, subagent)| parse_file(&path, subagent)).collect()
}

fn config_root() -> Option<PathBuf> {
    if let Some(directory) = env::var_os("CLAUDE_CONFIG_DIR").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(directory));
    }
    let home = env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".claude"))
}

fn parse_file(path: &Path, subagent: bool) -> Option<RawAgent> {
    let entries = read_jsonl(path);
    if entries.is_empty() {
        return None;
    }
    let mut session_id: Option<String> = None;
    for entry in &entries {
        if let Some(entry_session) = string_field(entry, "/sessionId") {
            if session_id.as_ref().is_some_and(|current| current != &entry_session) {
                return None;
            }
            session_id = Some(entry_session);
        }
    }
    let root_session_id = session_id?;
    let session_id = if subagent {
        path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned)?
    } else {
        root_session_id.clone()
    };
    let parent_session_id = subagent.then_some(root_session_id);
    let session_directory = entries.iter().find_map(|entry| string_field(entry, "/cwd"));
    let mut last_activity_ms: Option<i64> = None;
    let mut model = None;
    let mut latest_model: Option<(i64, usize)> = None;
    let mut workdir = None;
    let mut latest_workdir: Option<(i64, usize)> = None;

    for (index, entry) in entries.iter().enumerate() {
        let timestamp = timestamp_ms(entry);
        if let Some(timestamp) = timestamp {
            last_activity_ms = Some(last_activity_ms.map_or(timestamp, |current| current.max(timestamp)));
        }
        if entry.get("type").and_then(Value::as_str) == Some("assistant") {
            if let Some(next_model) = string_field(entry, "/message/model")
                && later(timestamp, index, &latest_model)
            {
                latest_model = Some((timestamp.unwrap_or(i64::MIN), index));
                model = Some(next_model);
            }
        }
        if let Some(next_workdir) = string_field(entry, "/cwd")
            && later(timestamp, index, &latest_workdir)
        {
            latest_workdir = Some((timestamp.unwrap_or(i64::MIN), index));
            workdir = Some(next_workdir);
        }
    }

    Some(
        StoreAgent {
            harness: "claude",
            session_id,
            parent_session_id,
            model,
            workdir,
            session_directory,
            last_activity_ms,
        }
        .into_raw(),
    )
}
