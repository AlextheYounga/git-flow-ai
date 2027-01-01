#[cfg(target_os = "linux")]
use super::AgentObservation;
use super::agents::RawAgent;
#[cfg(target_os = "linux")]
use std::{
    fs,
    path::{Path, PathBuf},
    str,
};

#[cfg(target_os = "linux")]
pub(super) fn scan() -> Vec<RawAgent> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut observations = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Ok(pid) = name.to_string_lossy().parse::<u32>() else {
            continue;
        };
        let proc_directory = PathBuf::from(format!("/proc/{pid}"));
        let Ok(cmdline) = fs::read(proc_directory.join("cmdline")) else {
            continue;
        };
        let Some(harness) = harness_from_cmdline(&cmdline) else {
            continue;
        };
        let Ok(cwd) = fs::read_link(proc_directory.join("cwd")) else {
            continue;
        };
        let cwd = if cwd.is_absolute() { cwd } else { proc_directory.join(cwd) };
        let session_id = session_from_environ(&proc_directory, harness);
        let workdir = cwd.to_string_lossy().into_owned();
        observations.push(RawAgent {
            observation: AgentObservation {
                harness: harness.to_owned(),
                evidence: "process".to_owned(),
                session_id,
                parent_session_id: None,
                model: None,
                workdir: Some(workdir),
                last_activity_at: None,
                pid: Some(pid),
            },
            session_directory: Some(cwd),
        });
    }
    observations
}

#[cfg(not(target_os = "linux"))]
pub(super) fn scan() -> Vec<RawAgent> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn harness_from_cmdline(cmdline: &[u8]) -> Option<&'static str> {
    for token in cmdline.split(|byte| *byte == 0).filter(|token| !token.is_empty()) {
        let token = String::from_utf8_lossy(token);
        let basename = Path::new(token.as_ref())
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(token.as_ref())
            .to_lowercase();
        let harness = match basename.as_str() {
            "opencode" => "opencode",
            "pi" => "pi",
            "claude" => "claude",
            "codex" => "codex",
            _ => continue,
        };
        return Some(harness);
    }
    None
}

#[cfg(target_os = "linux")]
fn session_from_environ(proc_directory: &Path, harness: &str) -> Option<String> {
    let contents = fs::read(proc_directory.join("environ")).ok()?;
    let entries = contents
        .split(|byte| *byte == 0)
        .filter_map(|entry| str::from_utf8(entry).ok())
        .filter_map(|entry| entry.split_once('='))
        .collect::<Vec<_>>();
    let preferred = match harness {
        "opencode" => "OPENCODE_SESSION_ID",
        "pi" => "PI_SESSION_ID",
        "claude" => "CLAUDE_CODE_SESSION_ID",
        "codex" => "CODEX_THREAD_ID",
        _ => return None,
    };
    for name in [preferred, "OPENCODE_SESSION_ID", "PI_SESSION_ID", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID"] {
        if let Some((_, value)) = entries.iter().find(|(entry_name, _)| *entry_name == name)
            && !value.is_empty()
        {
            return Some((*value).to_owned());
        }
    }
    None
}
