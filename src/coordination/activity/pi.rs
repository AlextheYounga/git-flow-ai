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
    let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()).map(PathBuf::from) else {
        return Vec::new();
    };
    let sessions = home.join(".pi/agent/sessions");
    let mut files = Vec::new();
    for session_directory in directories(&sessions) {
        files.extend(jsonl_files(&session_directory).into_iter().filter(|path| recent_file(path, cutoff_seconds)));
    }
    files.into_iter().filter_map(|path| parse_file(&path)).collect()
}

fn parse_file(path: &Path) -> Option<RawAgent> {
    let entries = read_jsonl(path);
    let header = entries.first()?;
    if header.get("type").and_then(Value::as_str) != Some("session") {
        return None;
    }
    let session_id = string_field(header, "/id")?;
    let session_directory = string_field(header, "/cwd");
    let parent_session_id = string_field(header, "/parentId").or_else(|| string_field(header, "/parent_id"));
    let mut last_activity_ms: Option<i64> = None;
    let mut model = None;
    let mut latest_model: Option<(i64, usize)> = None;
    let mut workdir = None;
    let mut latest_workdir: Option<(i64, usize)> = None;

    for (index, entry) in entries.iter().enumerate() {
        let timestamp = entry_timestamp(entry);
        if let Some(timestamp) = timestamp {
            last_activity_ms = Some(last_activity_ms.map_or(timestamp, |current| current.max(timestamp)));
        }
        let entry_type = entry.get("type").and_then(Value::as_str);
        let next_model = match entry_type {
            Some("model_change") => model_name(string_field(entry, "/provider"), string_field(entry, "/modelId")),
            Some("message") if entry.pointer("/message/role").and_then(Value::as_str) == Some("assistant") => {
                model_name(string_field(entry, "/message/provider"), string_field(entry, "/message/model"))
            }
            _ => None,
        };
        if let Some(next_model) = next_model
            && later(timestamp, index, &latest_model)
        {
            latest_model = Some((timestamp.unwrap_or(i64::MIN), index));
            model = Some(next_model);
        }
        if let Some(next_workdir) = string_field(entry, "/cwd").or_else(|| string_field(entry, "/workdir"))
            && later(timestamp, index, &latest_workdir)
        {
            latest_workdir = Some((timestamp.unwrap_or(i64::MIN), index));
            workdir = Some(next_workdir);
        }
    }

    let workdir = workdir
        .map(|workdir| resolve_workdir(&workdir, session_directory.as_deref()))
        .or_else(|| session_directory.clone());
    Some(
        StoreAgent {
            harness: "pi",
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

fn entry_timestamp(entry: &Value) -> Option<i64> {
    timestamp_ms(entry).or_else(|| entry.pointer("/message/timestamp").and_then(Value::as_i64))
}

fn model_name(provider: Option<String>, model: Option<String>) -> Option<String> {
    match (provider, model) {
        (Some(provider), Some(model)) => Some(format!("{provider}/{model}")),
        (None, Some(model)) => Some(model),
        _ => None,
    }
}

fn resolve_workdir(workdir: &str, session_directory: Option<&str>) -> String {
    let path = Path::new(workdir);
    if path.is_absolute() {
        return path.to_string_lossy().into_owned();
    }
    if let Some(directory) = session_directory {
        return Path::new(directory).join(path).to_string_lossy().into_owned();
    }
    path.to_string_lossy().into_owned()
}
