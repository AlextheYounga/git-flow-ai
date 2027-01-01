use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{
    PassiveCapture,
    command::command_may_create_commit,
    paths::{path_in_roots, worktree_roots},
    time::parse_iso_ms,
};
use crate::{
    authorship::AuthorRecord,
    git::Repo,
    prompts::{PromptRecord, redact::redact},
};

mod exec;

use exec::{CommandSpec, extract_exec_commands};

const CLOCK_TOLERANCE_MS: i64 = 1_000;
const ACTIVE_LOOKBACK_MS: i64 = 30 * 60 * 1_000;

struct Entry {
    value: Value,
    timestamp_ms: Option<i64>,
    line_index: usize,
}

struct ShellCall {
    call_id: String,
    workdir: Option<String>,
    timestamp_ms: i64,
    model: Option<String>,
    variant: Option<String>,
    message_id: String,
}

/// Capture the exact Codex thread named by `CODEX_THREAD_ID`. The rollout file
/// is located by exact thread id under Codex's sessions tree, validated against
/// session metadata and repository cwd, and accepted only when an in-flight
/// commit-producing shell call runs inside this repository.
pub(crate) fn capture(
    repo: &Repo,
    session_id: &str,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> Option<PassiveCapture> {
    let home = codex_home()?;
    let mut files = Vec::new();
    find_session_files(&home.join("sessions"), session_id, 0, &mut files);
    if files.len() != 1 {
        return None;
    }
    let entries = read_entries(&files[0])?;
    let meta = entries
        .iter()
        .find(|entry| entry.value.get("type").and_then(Value::as_str) == Some("session_meta"))
        .and_then(|entry| entry.value.get("payload"))?;
    let meta_id = meta.get("id").or_else(|| meta.get("session_id")).and_then(Value::as_str)?;
    if meta_id != session_id {
        return None;
    }
    let session_cwd = meta.get("cwd").and_then(Value::as_str).filter(|value| !value.is_empty())?;
    let worktrees = worktree_roots(repo);
    if !path_in_roots(Path::new(session_cwd), &worktrees) {
        return None;
    }
    let provider =
        meta.get("model_provider").and_then(Value::as_str).filter(|value| !value.is_empty()).unwrap_or("openai");

    let (calls, outputs) = collect_calls(&entries, session_id, session_cwd, &worktrees);
    let active = calls
        .iter()
        .filter(|call| {
            !outputs.contains_key(&call.call_id)
                && call.timestamp_ms <= now_ms.saturating_add(CLOCK_TOLERANCE_MS)
                && call.timestamp_ms >= now_ms.saturating_sub(ACTIVE_LOOKBACK_MS)
                && path_in_roots(&effective_workdir(session_cwd, call.workdir.as_deref()), &worktrees)
        })
        .max_by_key(|call| call.timestamp_ms)?;

    let author = if want_author {
        active.model.as_deref().filter(|model| !model.is_empty() && *model != "<synthetic>").map(|model| AuthorRecord {
            harness: "codex".to_owned(),
            session_id: session_id.to_owned(),
            message_id: active.message_id.clone(),
            time: active.timestamp_ms,
            provider: provider.to_owned(),
            model: model.to_owned(),
            variant: active.variant.clone().unwrap_or_default(),
            agent: String::new(),
        })
    } else {
        None
    };

    let prompts = if want_prompts {
        let previous = calls
            .iter()
            .filter(|call| {
                outputs.get(&call.call_id).is_some_and(|failed| !*failed)
                    && call.timestamp_ms < active.timestamp_ms
                    && path_in_roots(&effective_workdir(session_cwd, call.workdir.as_deref()), &worktrees)
            })
            .map(|call| call.timestamp_ms)
            .max();
        collect_prompts(&entries, session_id, previous, active.timestamp_ms)
    } else {
        Vec::new()
    };
    Some(PassiveCapture { author, prompts })
}

fn codex_home() -> Option<PathBuf> {
    if let Some(directory) = env::var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(directory));
    }
    let home = env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".codex"))
}

fn find_session_files(directory: &Path, session_id: &str, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > 6 || found.len() > 1 {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            find_session_files(&path, session_id, depth + 1, found);
        } else if file_type.is_file() {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with("rollout-") && name.ends_with(&format!("-{session_id}.jsonl")) {
                found.push(path);
                if found.len() > 1 {
                    return;
                }
            }
        }
    }
}

fn read_entries(path: &Path) -> Option<Vec<Entry>> {
    let contents = fs::read_to_string(path).ok()?;
    let mut entries = Vec::new();
    for (line_index, line) in contents.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        entries.push(Entry {
            timestamp_ms: value.get("timestamp").and_then(Value::as_str).and_then(parse_iso_ms),
            value,
            line_index,
        });
    }
    Some(entries)
}

fn collect_calls(
    entries: &[Entry],
    session_id: &str,
    session_cwd: &str,
    worktrees: &[PathBuf],
) -> (Vec<ShellCall>, BTreeMap<String, bool>) {
    let mut calls = Vec::new();
    let mut outputs = BTreeMap::new();
    let mut model: Option<String> = None;
    let mut effort: Option<String> = None;
    for entry in entries {
        let Some(payload) = entry.value.get("payload") else {
            continue;
        };
        let entry_type = entry.value.get("type").and_then(Value::as_str);
        let payload_type = payload.get("type").and_then(Value::as_str);
        if entry_type == Some("turn_context") {
            if let Some(next) = payload
                .get("model")
                .and_then(Value::as_str)
                .or_else(|| payload.pointer("/collaboration_mode/settings/model").and_then(Value::as_str))
                .filter(|value| !value.is_empty())
            {
                model = Some(next.to_owned());
            }
            if let Some(next) = payload.get("effort").and_then(Value::as_str).filter(|value| !value.is_empty()) {
                effort = Some(next.to_owned());
            }
            continue;
        }
        match payload_type {
            Some("function_call_output" | "custom_tool_call_output") => {
                let Some(call_id) = payload.get("call_id").and_then(Value::as_str) else {
                    continue;
                };
                outputs.insert(call_id.to_owned(), payload.get("output").is_some_and(output_failed));
            }
            Some("function_call" | "custom_tool_call") => {
                let Some(call_id) = payload.get("call_id").and_then(Value::as_str) else {
                    continue;
                };
                let Some(timestamp_ms) = entry.timestamp_ms else {
                    continue;
                };
                let specs = commands_from_payload(payload);
                let Some(spec) = specs.into_iter().find(|spec| {
                    command_may_create_commit(&spec.command)
                        && path_in_roots(&effective_workdir(session_cwd, spec.workdir.as_deref()), worktrees)
                }) else {
                    continue;
                };
                calls.push(ShellCall {
                    call_id: call_id.to_owned(),
                    workdir: spec.workdir,
                    timestamp_ms,
                    model: model.clone(),
                    variant: effort.clone(),
                    message_id: format!("codex:{session_id}:{call_id}"),
                });
            }
            _ => {}
        }
    }
    (calls, outputs)
}

fn commands_from_payload(payload: &Value) -> Vec<CommandSpec> {
    match (payload.get("type").and_then(Value::as_str), payload.get("name").and_then(Value::as_str)) {
        (Some("function_call"), Some("exec_command")) => {
            let Some(arguments) = payload.get("arguments").and_then(Value::as_str) else {
                return Vec::new();
            };
            let Ok(arguments) = serde_json::from_str::<Value>(arguments) else {
                return Vec::new();
            };
            let Some(command) = arguments.get("cmd").and_then(Value::as_str).filter(|value| !value.trim().is_empty())
            else {
                return Vec::new();
            };
            vec![CommandSpec {
                command: command.to_owned(),
                workdir: arguments.get("workdir").and_then(Value::as_str).map(str::to_owned),
            }]
        }
        (Some("custom_tool_call"), Some("exec")) => {
            payload.get("input").and_then(Value::as_str).map_or_default(extract_exec_commands)
        }
        _ => Vec::new(),
    }
}

fn effective_workdir(session_cwd: &str, workdir: Option<&str>) -> PathBuf {
    match workdir.filter(|value| !value.trim().is_empty()) {
        Some(workdir) => {
            let path = Path::new(workdir);
            if path.is_absolute() { path.to_path_buf() } else { Path::new(session_cwd).join(path) }
        }
        None => PathBuf::from(session_cwd),
    }
}

fn output_failed(output: &Value) -> bool {
    match output {
        Value::String(text) => json_exit_failed(text).unwrap_or_else(|| text_failed(text)),
        Value::Array(items) => {
            let text =
                items.iter().filter_map(|item| item.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n");
            json_exit_failed(&text).unwrap_or_else(|| text_failed(&text))
        }
        _ => false,
    }
}

fn json_exit_failed(text: &str) -> Option<bool> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let code = value.get("metadata")?.get("exit_code")?.as_i64()?;
    Some(code != 0)
}

fn text_failed(text: &str) -> bool {
    if let Some(position) = text.find("Process exited with code ") {
        let rest = &text[position + "Process exited with code ".len()..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(code) = digits.parse::<i64>() {
            return code != 0;
        }
    }
    text.contains("Script failed") || text.contains("aborted by user")
}

fn collect_prompts(
    entries: &[Entry],
    session_id: &str,
    previous_start: Option<i64>,
    active_start: i64,
) -> Vec<PromptRecord> {
    let mut prompts = Vec::new();
    for entry in entries {
        if entry.value.get("type").and_then(Value::as_str) != Some("event_msg") {
            continue;
        }
        let Some(payload) = entry.value.get("payload") else {
            continue;
        };
        if payload.get("type").and_then(Value::as_str) != Some("user_message") {
            continue;
        }
        let Some(text) = payload.get("message").and_then(Value::as_str) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let Some(timestamp_ms) = entry.timestamp_ms else {
            continue;
        };
        if previous_start.is_some_and(|previous| timestamp_ms <= previous)
            || timestamp_ms > active_start.saturating_add(CLOCK_TOLERANCE_MS)
        {
            continue;
        }
        prompts.push(PromptRecord {
            harness: "codex".to_owned(),
            session_id: session_id.to_owned(),
            message_id: format!("codex:{session_id}:line:{}", entry.line_index),
            time: timestamp_ms,
            text: redact(text),
        });
    }
    prompts.sort_by_key(|prompt| (prompt.time, prompt.message_id.clone()));
    prompts
}
