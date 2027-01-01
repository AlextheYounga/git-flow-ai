use std::{
    env, fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{
    agents::RawAgent,
    store::{StoreAgent, later, read_jsonl, recent_file, string_field, timestamp_ms},
};

pub(super) fn scan(cutoff_seconds: i64) -> Vec<RawAgent> {
    let Some(home) = codex_home() else {
        return Vec::new();
    };
    let mut files = Vec::new();
    collect_rollouts(&home.join("sessions"), cutoff_seconds, &mut files);
    files.sort();
    files.dedup();
    files.into_iter().filter_map(|path| parse_file(&path)).collect()
}

fn codex_home() -> Option<PathBuf> {
    if let Some(directory) = env::var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(directory));
    }
    let home = env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".codex"))
}

fn collect_rollouts(directory: &Path, cutoff_seconds: i64, files: &mut Vec<PathBuf>) {
    let mut pending = vec![directory.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let is_rollout = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("rollout-") && name.ends_with(".jsonl"));
            if is_rollout && recent_file(&path, cutoff_seconds) {
                files.push(path);
            }
        }
    }
}

fn parse_file(path: &Path) -> Option<RawAgent> {
    let entries = read_jsonl(path);
    let meta = entries.iter().find(|entry| entry.get("type").and_then(Value::as_str) == Some("session_meta"))?;
    let session_id = string_field(meta, "/payload/id").or_else(|| string_field(meta, "/payload/session_id"))?;
    let session_directory = string_field(meta, "/payload/cwd");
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
        let entry_type = entry.get("type").and_then(Value::as_str);
        if matches!(entry_type, Some("turn_context" | "event_msg" | "event")) {
            let next_model = string_field(entry, "/payload/model")
                .or_else(|| string_field(entry, "/payload/collaboration_mode/settings/model"));
            if let Some(next_model) = next_model
                && later(timestamp, index, &latest_model)
            {
                latest_model = Some((timestamp.unwrap_or(i64::MIN), index));
                model = Some(next_model);
            }
        }
        if let Some(next_workdir) = entry_workdir(entry)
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
            harness: "codex",
            session_id,
            parent_session_id: None,
            model,
            workdir,
            session_directory,
            last_activity_ms,
        }
        .into_raw(),
    )
}

fn entry_workdir(entry: &Value) -> Option<String> {
    for pointer in
        ["/cwd", "/workdir", "/payload/cwd", "/payload/workdir", "/payload/arguments/workdir", "/payload/input/workdir"]
    {
        if let Some(workdir) = string_field(entry, pointer) {
            return Some(workdir);
        }
    }
    for pointer in ["/payload/arguments", "/payload/input"] {
        let Some(encoded) = entry.pointer(pointer).and_then(Value::as_str) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(encoded) else {
            continue;
        };
        if let Some(workdir) = string_field(&value, "/workdir") {
            return Some(workdir);
        }
    }
    None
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
