use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{
    command::command_may_create_commit,
    paths::{path_in_roots, worktree_roots},
};
use crate::{
    authorship::AuthorRecord,
    git::Repo,
    prompts::{PromptRecord, redact::redact},
};

const CLOCK_TOLERANCE_MS: i64 = 1_000;

pub(crate) struct PiCapture {
    pub author: Option<AuthorRecord>,
    pub prompts: Vec<PromptRecord>,
}

struct Entry {
    id: String,
    parent_id: Option<String>,
    time_ms: Option<i64>,
    value: Value,
}

struct ModelInfo {
    provider: Option<String>,
    model: Option<String>,
    variant: Option<String>,
    entry_id: Option<String>,
}

/// Read the exact session file named by `PI_SESSION_FILE` for the exact
/// `PI_SESSION_ID`. Ephemeral sessions have no file and therefore contribute
/// no prompts, but their current shell environment can still identify the
/// model. A file whose header disagrees with the session id or repository cwd
/// is ignored entirely rather than matched by recency.
pub(crate) fn capture(
    repo: &Repo,
    session_id: &str,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> Option<PiCapture> {
    let file = env::var_os("PI_SESSION_FILE").filter(|value| !value.is_empty()).map(PathBuf::from);
    let Some(file) = file else {
        let author = want_author.then(|| env_author(session_id, now_ms, None)).flatten();
        return Some(PiCapture { author, prompts: Vec::new() });
    };
    if !file.is_file() {
        return None;
    }
    let contents = fs::read_to_string(&file).ok()?;
    let mut lines = contents.lines().filter(|line| !line.trim().is_empty());
    let header: Value = serde_json::from_str(lines.next()?).ok()?;
    if header.get("type").and_then(Value::as_str) != Some("session")
        || header.get("id").and_then(Value::as_str) != Some(session_id)
    {
        return None;
    }
    let cwd = header.get("cwd").and_then(Value::as_str).filter(|value| !value.is_empty())?;
    let roots = worktree_roots(repo);
    if !path_in_roots(Path::new(cwd), &roots) {
        return None;
    }

    let mut entries = Vec::new();
    for line in lines {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(id) = value.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
            continue;
        };
        let parent_id = value.get("parentId").and_then(Value::as_str).map(str::to_owned);
        let time_ms = parse_iso_ms(value.get("timestamp").and_then(Value::as_str).unwrap_or_default());
        entries.push(Entry { id: id.to_owned(), parent_id, time_ms, value });
    }
    let chain = active_chain(&entries);
    let model = scan_model(&entries, &chain);
    let author = if want_author {
        let provider = env_nonempty("PI_PROVIDER").or(model.provider);
        let model_name = env_nonempty("PI_MODEL").or(model.model);
        match (provider, model_name) {
            (Some(provider), Some(model_name)) => {
                let variant = env_nonempty("PI_REASONING_LEVEL").or(model.variant).unwrap_or_default();
                let message_id = model.entry_id.map_or_else(
                    || format!("pi:{session_id}:commit:{now_ms}"),
                    |entry_id| format!("pi:{session_id}:{entry_id}"),
                );
                Some(AuthorRecord {
                    harness: "pi".to_owned(),
                    session_id: session_id.to_owned(),
                    message_id,
                    time: now_ms,
                    provider,
                    model: model_name,
                    variant,
                    agent: String::new(),
                })
            }
            _ => None,
        }
    } else {
        None
    };
    let prompts = if want_prompts { collect_prompts(&entries, &chain, session_id, now_ms) } else { Vec::new() };
    Some(PiCapture { author, prompts })
}

fn env_author(session_id: &str, now_ms: i64, entry_id: Option<&str>) -> Option<AuthorRecord> {
    let provider = env_nonempty("PI_PROVIDER")?;
    let model = env_nonempty("PI_MODEL")?;
    let message_id = entry_id
        .map_or_else(|| format!("pi:{session_id}:commit:{now_ms}"), |entry_id| format!("pi:{session_id}:{entry_id}"));
    Some(AuthorRecord {
        harness: "pi".to_owned(),
        session_id: session_id.to_owned(),
        message_id,
        time: now_ms,
        provider,
        model,
        variant: env_nonempty("PI_REASONING_LEVEL").unwrap_or_default(),
        agent: String::new(),
    })
}

fn env_nonempty(name: &str) -> Option<String> {
    env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}

fn active_chain(entries: &[Entry]) -> Vec<usize> {
    let Some(mut index) = entries.len().checked_sub(1) else {
        return Vec::new();
    };
    let by_id: BTreeMap<&str, usize> =
        entries.iter().enumerate().map(|(position, entry)| (entry.id.as_str(), position)).collect();
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(index) {
            break;
        }
        chain.push(index);
        let Some(parent) = entries[index].parent_id.as_deref() else {
            break;
        };
        let Some(parent_index) = by_id.get(parent).copied() else {
            break;
        };
        index = parent_index;
    }
    chain.reverse();
    chain
}

fn scan_model(entries: &[Entry], chain: &[usize]) -> ModelInfo {
    let mut info = ModelInfo { provider: None, model: None, variant: None, entry_id: None };
    for &index in chain {
        let entry = &entries[index];
        match entry.value.get("type").and_then(Value::as_str) {
            Some("model_change") => {
                if let Some(provider) =
                    entry.value.get("provider").and_then(Value::as_str).filter(|value| !value.is_empty())
                {
                    info.provider = Some(provider.to_owned());
                }
                if let Some(model) =
                    entry.value.get("modelId").and_then(Value::as_str).filter(|value| !value.is_empty())
                {
                    info.model = Some(model.to_owned());
                }
            }
            Some("thinking_level_change") => {
                if let Some(level) =
                    entry.value.get("thinkingLevel").and_then(Value::as_str).filter(|value| !value.is_empty())
                {
                    info.variant = Some(level.to_owned());
                }
            }
            Some("message") => {
                let Some(message) = entry.value.get("message") else {
                    continue;
                };
                if message.get("role").and_then(Value::as_str) != Some("assistant") {
                    continue;
                }
                if let Some(provider) =
                    message.get("provider").and_then(Value::as_str).filter(|value| !value.is_empty())
                {
                    info.provider = Some(provider.to_owned());
                }
                if let Some(model) = message.get("model").and_then(Value::as_str).filter(|value| !value.is_empty()) {
                    info.model = Some(model.to_owned());
                }
                if let Some(level) =
                    message.get("thinkingLevel").and_then(Value::as_str).filter(|value| !value.is_empty())
                {
                    info.variant = Some(level.to_owned());
                }
                info.entry_id = Some(entry.id.clone());
            }
            _ => {}
        }
    }
    info
}

fn collect_prompts(entries: &[Entry], chain: &[usize], session_id: &str, now_ms: i64) -> Vec<PromptRecord> {
    let mut results: BTreeMap<String, bool> = BTreeMap::new();
    for &index in chain {
        let entry = &entries[index];
        let Some(message) = entry.value.get("message") else {
            continue;
        };
        if message.get("role").and_then(Value::as_str) != Some("toolResult") {
            continue;
        }
        if let Some(call_id) = message.get("toolCallId").and_then(Value::as_str) {
            let is_error = message.get("isError").and_then(Value::as_bool).unwrap_or(false);
            results.insert(call_id.to_owned(), is_error);
        }
    }
    let mut previous_start: Option<i64> = None;
    for &index in chain {
        let entry = &entries[index];
        let Some(message) = entry.value.get("message") else {
            continue;
        };
        if message.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(blocks) = message.get("content").and_then(Value::as_array) else {
            continue;
        };
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("toolCall")
                || block.get("name").and_then(Value::as_str) != Some("bash")
            {
                continue;
            }
            let Some(command) =
                block.get("arguments").and_then(|arguments| arguments.get("command")).and_then(Value::as_str)
            else {
                continue;
            };
            if !command_may_create_commit(command) {
                continue;
            }
            let call_id = block.get("id").and_then(Value::as_str).unwrap_or_default();
            if results.get(call_id).is_some_and(|is_error| !*is_error)
                && let Some(time) = entry.time_ms
                && time <= now_ms.saturating_add(CLOCK_TOLERANCE_MS)
            {
                previous_start = Some(previous_start.map_or(time, |current| current.max(time)));
            }
        }
    }
    let mut prompts = Vec::new();
    for &index in chain {
        let entry = &entries[index];
        let Some(message) = entry.value.get("message") else {
            continue;
        };
        if message.get("role").and_then(Value::as_str) != Some("user") {
            continue;
        }
        let Some(text) = message_text(message.get("content")) else {
            continue;
        };
        let Some(time) = message.get("timestamp").and_then(Value::as_i64).or(entry.time_ms) else {
            continue;
        };
        if previous_start.is_some_and(|previous| time <= previous) || time > now_ms.saturating_add(CLOCK_TOLERANCE_MS) {
            continue;
        }
        prompts.push(PromptRecord {
            harness: "pi".to_owned(),
            session_id: session_id.to_owned(),
            message_id: format!("pi:{session_id}:{}", entry.id),
            time,
            text: redact(&text),
        });
    }
    prompts
}

fn message_text(content: Option<&Value>) -> Option<String> {
    let content = content?;
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn parse_iso_ms(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (date, rest) = trimmed.split_once(['T', ' '])?;
    let (time, offset_minutes) = if let Some(time) = rest.strip_suffix('Z') {
        (time, 0_i64)
    } else if let Some(position) = rest.rfind(['+', '-']) {
        let sign = if rest.as_bytes().get(position) == Some(&b'+') { 1_i64 } else { -1_i64 };
        let zone = &rest[position + 1..];
        let (hours, minutes) = zone.split_once(':')?;
        let offset = hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?;
        (&rest[..position], sign * offset)
    } else {
        (rest, 0_i64)
    };
    let mut date_parts = date.split('-');
    let year = date_parts.next()?.parse::<i64>().ok()?;
    let month = date_parts.next()?.parse::<i64>().ok()?;
    let day = date_parts.next()?.parse::<i64>().ok()?;
    let mut time_parts = time.split(':');
    let hour = time_parts.next()?.parse::<i64>().ok()?;
    let minute = time_parts.next()?.parse::<i64>().ok()?;
    let seconds_text = time_parts.next()?;
    let (seconds_text, fraction_text) = seconds_text.split_once('.').unwrap_or((seconds_text, ""));
    let second = seconds_text.parse::<i64>().ok()?;
    let mut millis_text = fraction_text.chars().take(3).collect::<String>();
    while millis_text.len() < 3 {
        millis_text.push('0');
    }
    let millis = millis_text.parse::<i64>().ok()?;
    let days = days_from_civil(year, month, day);
    let seconds = days.checked_mul(86_400)? + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    Some(seconds.checked_mul(1_000)? + millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
