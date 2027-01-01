use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

use crate::harness::time::parse_iso_ms;

use super::{AgentObservation, agents::RawAgent};

pub(super) struct StoreAgent {
    pub harness: &'static str,
    pub session_id: String,
    pub parent_session_id: Option<String>,
    pub model: Option<String>,
    pub workdir: Option<String>,
    pub session_directory: Option<String>,
    pub last_activity_ms: Option<i64>,
}

impl StoreAgent {
    pub(super) fn into_raw(self) -> RawAgent {
        RawAgent {
            observation: AgentObservation {
                harness: self.harness.to_owned(),
                evidence: "session_store".to_owned(),
                session_id: Some(self.session_id),
                parent_session_id: self.parent_session_id,
                model: self.model,
                workdir: self.workdir,
                last_activity_at: self.last_activity_ms.map(|timestamp| timestamp.div_euclid(1_000)),
                pid: None,
            },
            session_directory: self.session_directory.map(PathBuf::from),
        }
    }
}

pub(super) fn recent_file(path: &Path, cutoff_seconds: i64) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    system_time_seconds(modified).is_some_and(|timestamp| timestamp >= cutoff_seconds)
}

pub(super) fn read_jsonl(path: &Path) -> Vec<Value> {
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };
    contents
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

pub(super) fn directories(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut directories = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_dir()))
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    directories.sort();
    directories
}

pub(super) fn jsonl_files(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut files = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_file()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|extension| extension.to_str()) == Some("jsonl"))
        .collect::<Vec<_>>();
    files.sort();
    files
}

pub(super) fn timestamp_ms(value: &Value) -> Option<i64> {
    let timestamp = value.get("timestamp")?;
    if let Some(text) = timestamp.as_str() { parse_iso_ms(text) } else { timestamp.as_i64() }
}

pub(super) fn string_field(value: &Value, pointer: &str) -> Option<String> {
    value.pointer(pointer).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}

pub(super) fn later(timestamp: Option<i64>, index: usize, latest: &Option<(i64, usize)>) -> bool {
    let candidate = (timestamp.unwrap_or(i64::MIN), index);
    latest.as_ref().is_none_or(|current| candidate > *current)
}

fn system_time_seconds(time: SystemTime) -> Option<i64> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(duration.as_secs()).ok()
}
