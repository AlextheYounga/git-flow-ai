use std::{
    collections::{BTreeMap, BTreeSet},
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

const CLOCK_TOLERANCE_MS: i64 = 1_000;
const ACTIVE_LOOKBACK_MS: i64 = 30 * 60 * 1_000;

struct Entry {
    value: Value,
    timestamp_ms: Option<i64>,
    cwd: Option<String>,
    root: bool,
}

struct ToolUse {
    id: String,
    command: String,
    timestamp_ms: i64,
    cwd: Option<String>,
    model: Option<String>,
    message_id: String,
}

struct ToolResult {
    failed: bool,
}

/// Capture the exact Claude Code session named by `CLAUDE_CODE_SESSION_ID`.
/// The session transcript is located by exact filename under Claude's projects
/// directory, validated by `sessionId` on every entry, and accepted only when
/// an in-flight commit-producing Bash call names a working directory inside
/// this repository. Subagent transcripts belong to the same root session and
/// can supply the exact model for a commit while prompts come from the root
/// transcript.
pub(crate) fn capture(
    repo: &Repo,
    session_id: &str,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> Option<PassiveCapture> {
    let root = config_root()?;
    let projects = root.join("projects");
    if !projects.is_dir() {
        return None;
    }
    let worktrees = worktree_roots(repo);
    let mut captured = None;
    for project in fs::read_dir(&projects).ok()?.flatten() {
        let project_dir = project.path();
        if !project_dir.is_dir() {
            continue;
        }
        let transcript = project_dir.join(format!("{session_id}.jsonl"));
        if !transcript.is_file() {
            continue;
        }
        let Some(result) = capture_from_transcript(
            &project_dir,
            &transcript,
            session_id,
            now_ms,
            &worktrees,
            want_prompts,
            want_author,
        ) else {
            continue;
        };
        if captured.is_some() {
            // More than one transcript claiming the same exact session is
            // ambiguous; refuse to guess.
            return None;
        }
        captured = Some(result);
    }
    captured
}

fn config_root() -> Option<PathBuf> {
    if let Some(directory) = env::var_os("CLAUDE_CONFIG_DIR").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(directory));
    }
    let home = env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".claude"))
}

fn capture_from_transcript(
    project_dir: &Path,
    transcript: &Path,
    session_id: &str,
    now_ms: i64,
    worktrees: &[PathBuf],
    want_prompts: bool,
    want_author: bool,
) -> Option<PassiveCapture> {
    let mut entries = read_entries(transcript, session_id, true)?;
    let subagents = project_dir.join(session_id).join("subagents");
    if subagents.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(&subagents)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("jsonl"))
            .collect();
        files.sort();
        for file in files {
            if let Some(mut subagent) = read_entries(&file, session_id, false) {
                entries.append(&mut subagent);
            }
        }
    }
    if entries.is_empty() {
        return None;
    }

    let (uses, results) = collect_tool_events(&entries);
    let active = uses
        .iter()
        .filter(|tool| {
            command_may_create_commit(&tool.command)
                && !results.contains_key(&tool.id)
                && tool.timestamp_ms <= now_ms.saturating_add(CLOCK_TOLERANCE_MS)
                && tool.timestamp_ms >= now_ms.saturating_sub(ACTIVE_LOOKBACK_MS)
                && tool.cwd.as_deref().is_some_and(|cwd| path_in_roots(Path::new(cwd), worktrees))
        })
        .max_by_key(|tool| tool.timestamp_ms)?;
    if !active.cwd.as_deref().is_some_and(|cwd| path_in_roots(Path::new(cwd), worktrees)) {
        return None;
    }

    let author = if want_author {
        active.model.as_deref().filter(|model| !model.is_empty() && *model != "<synthetic>").map(|model| AuthorRecord {
            harness: "claude".to_owned(),
            session_id: session_id.to_owned(),
            message_id: active.message_id.clone(),
            time: active.timestamp_ms,
            provider: "anthropic".to_owned(),
            model: model.to_owned(),
            variant: String::new(),
            agent: String::new(),
        })
    } else {
        None
    };

    let prompts = if want_prompts {
        let previous = uses
            .iter()
            .filter(|tool| {
                command_may_create_commit(&tool.command)
                    && results.get(&tool.id).is_some_and(|result| !result.failed)
                    && tool.timestamp_ms < active.timestamp_ms
                    && tool.cwd.as_deref().is_some_and(|cwd| path_in_roots(Path::new(cwd), worktrees))
            })
            .map(|tool| tool.timestamp_ms)
            .max();
        collect_prompts(&entries, session_id, previous, active.timestamp_ms, worktrees)
    } else {
        Vec::new()
    };
    Some(PassiveCapture { author, prompts })
}

fn read_entries(path: &Path, session_id: &str, root: bool) -> Option<Vec<Entry>> {
    let contents = fs::read_to_string(path).ok()?;
    let mut entries = Vec::new();
    let mut saw_session = false;
    for line in contents.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match value.get("sessionId").and_then(Value::as_str) {
            Some(entry_session) if entry_session == session_id => saw_session = true,
            Some(_) => return None,
            None => {}
        }
        entries.push(Entry {
            timestamp_ms: value.get("timestamp").and_then(Value::as_str).and_then(parse_iso_ms),
            cwd: value.get("cwd").and_then(Value::as_str).map(str::to_owned),
            value,
            root,
        });
    }
    saw_session.then_some(entries)
}

fn collect_tool_events(entries: &[Entry]) -> (Vec<ToolUse>, BTreeMap<String, ToolResult>) {
    let mut uses = Vec::new();
    let mut results = BTreeMap::new();
    for entry in entries {
        match entry.value.get("type").and_then(Value::as_str) {
            Some("assistant") => {
                let message = entry.value.get("message").unwrap_or(&Value::Null);
                let model = message.get("model").and_then(Value::as_str).map(str::to_owned);
                let message_id = entry.value.get("uuid").and_then(Value::as_str).map_or_else(
                    || {
                        format!(
                            "claude:{}:unknown",
                            entry.value.get("sessionId").and_then(Value::as_str).unwrap_or_default()
                        )
                    },
                    |uuid| {
                        format!(
                            "claude:{}:{uuid}",
                            entry.value.get("sessionId").and_then(Value::as_str).unwrap_or_default()
                        )
                    },
                );
                let Some(blocks) = message.get("content").and_then(Value::as_array) else {
                    continue;
                };
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) != Some("tool_use")
                        || block.get("name").and_then(Value::as_str) != Some("Bash")
                    {
                        continue;
                    }
                    let Some(command) =
                        block.get("input").and_then(|input| input.get("command")).and_then(Value::as_str)
                    else {
                        continue;
                    };
                    let Some(timestamp_ms) = entry.timestamp_ms else {
                        continue;
                    };
                    let Some(id) = block.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    uses.push(ToolUse {
                        id: id.to_owned(),
                        command: command.to_owned(),
                        timestamp_ms,
                        cwd: entry.cwd.clone(),
                        model: model.clone(),
                        message_id: message_id.clone(),
                    });
                }
            }
            Some("user") => {
                let Some(blocks) =
                    entry.value.get("message").and_then(|message| message.get("content")).and_then(Value::as_array)
                else {
                    continue;
                };
                let interrupted = entry
                    .value
                    .get("toolUseResult")
                    .and_then(|result| result.get("interrupted"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                        continue;
                    }
                    let Some(id) = block.get("tool_use_id").and_then(Value::as_str) else {
                        continue;
                    };
                    let failed = interrupted || block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                    results.insert(id.to_owned(), ToolResult { failed });
                }
            }
            _ => {}
        }
    }
    (uses, results)
}

fn collect_prompts(
    entries: &[Entry],
    session_id: &str,
    previous_start: Option<i64>,
    active_start: i64,
    worktrees: &[PathBuf],
) -> Vec<PromptRecord> {
    let mut prompts = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in entries {
        if !entry.root || entry.value.get("type").and_then(Value::as_str) != Some("user") {
            continue;
        }
        if entry.value.get("isSidechain").and_then(Value::as_bool) == Some(true)
            || entry.value.get("isMeta").and_then(Value::as_bool) == Some(true)
            || entry.value.get("isCompactSummary").and_then(Value::as_bool) == Some(true)
            || entry.value.get("isVisibleInTranscriptOnly").and_then(Value::as_bool) == Some(true)
            || entry.value.get("toolUseResult").is_some()
        {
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
        if !entry.cwd.as_deref().is_some_and(|cwd| path_in_roots(Path::new(cwd), worktrees)) {
            continue;
        }
        let Some(text) = entry.value.get("message").and_then(|message| message.get("content")).and_then(prompt_text)
        else {
            continue;
        };
        if !genuine_prompt(&text) {
            continue;
        }
        let Some(uuid) = entry.value.get("uuid").and_then(Value::as_str).filter(|uuid| !uuid.is_empty()) else {
            continue;
        };
        let message_id = format!("claude:{session_id}:{uuid}");
        if !seen.insert(message_id.clone()) {
            continue;
        }
        prompts.push(PromptRecord {
            harness: "claude".to_owned(),
            session_id: session_id.to_owned(),
            message_id,
            time: timestamp_ms,
            text: redact(&text),
        });
    }
    prompts.sort_by_key(|prompt| (prompt.time, prompt.message_id.clone()));
    prompts
}

fn prompt_text(content: &Value) -> Option<String> {
    match content {
        Value::String(text) => (!text.is_empty()).then(|| text.clone()),
        Value::Array(blocks) => {
            if blocks.iter().any(|block| block.get("type").and_then(Value::as_str) != Some("text")) {
                return None;
            }
            let text = blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n");
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

fn genuine_prompt(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && !trimmed.starts_with("<command-")
        && !trimmed.starts_with("<local-command")
        && !trimmed.starts_with("[Request interrupted")
}
