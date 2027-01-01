use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[path = "commit_capture/claude.rs"]
mod claude;
#[path = "commit_capture/codex.rs"]
mod codex;
#[path = "commit_capture/extra.rs"]
mod extra;
#[path = "commit_capture/hooks.rs"]
mod hooks;
#[path = "commit_capture/opencode.rs"]
mod opencode;
#[path = "commit_capture/pi.rs"]
mod pi;

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

fn iso_ms(milliseconds: i64) -> String {
    let seconds = milliseconds.div_euclid(1_000);
    let millis = milliseconds.rem_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = shifted_month + if shifted_month < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        time / 3_600,
        (time % 3_600) / 60,
        time % 60
    )
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).expect("inspect hook").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).expect("make hook executable");
    }
}

/// Install real Git hooks that invoke the production hidden CLI entrypoints.
/// The scripts use `exec` so the Rust process is directly parented by Git,
/// matching the hook dispatcher launchers used in production.
fn install_hooks(repo: &Path, kinds: &[&str]) {
    let hooks = repo.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("create hooks directory");
    let binary = shell_quote(env!("CARGO_BIN_EXE_git-flow"));
    for kind in kinds {
        let (name, body) = match *kind {
            "pre-commit" => ("pre-commit", format!("#!/bin/sh\nexec {binary} provenance pre-commit\n")),
            "commit-msg" => ("commit-msg", format!("#!/bin/sh\nexec {binary} provenance commit-msg \"$1\"\n")),
            "post-commit" => ("post-commit", format!("#!/bin/sh\nexec {binary} provenance post-commit\n")),
            other => panic!("unsupported hook kind {other}"),
        };
        write_executable(&hooks.join(name), &body);
    }
}

fn initialize_identity_config(repo: &Path) {
    git_ok(repo, &["config", "gitflow.version", "1.0"]);
    git_ok(repo, &["config", "gitflow.notes.enabled", "true"]);
    git_ok(repo, &["config", "gitflow.authorship.mode", "notes"]);
}

fn stage_file(repo: &Path, name: &str, contents: &str) {
    fs::write(repo.join(name), contents).expect("write staged file");
    git_ok(repo, &["add", name]);
}

fn commit_env(repo: &Path, envs: &[(&str, &str)], message: &str) -> Output {
    command_with_env("git", repo, &["commit", "-q", "-m", message], envs)
}

fn register_agent(repo: &Path, session: &str, model: &str) {
    let output = command_with_env(
        env!("CARGO_BIN_EXE_git-flow"),
        repo,
        &[
            "agents",
            "register",
            "--name",
            "Capture agent",
            "--task",
            "Commit provenance",
            "--model",
            model,
            "--session",
            session,
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "register failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write_pi_session(cwd: &Path, path: &Path, session_id: &str, prompts: &[(&str, i64, &str)]) {
    let mut lines = vec![
        json!({
            "type": "session",
            "version": 3,
            "id": session_id,
            "timestamp": "2027-01-01T00:00:00.000Z",
            "cwd": cwd.to_string_lossy(),
        })
        .to_string(),
    ];
    let mut parent: Option<String> = None;
    for (index, (entry_id, timestamp, text)) in prompts.iter().enumerate() {
        let line = json!({
            "type": "message",
            "id": entry_id,
            "parentId": parent,
            "timestamp": "2027-01-01T00:00:00.000Z",
            "message": {
                "role": "user",
                "content": [{"type": "text", "text": text}],
                "timestamp": timestamp,
            }
        });
        lines.push(line.to_string());
        parent = Some((*entry_id).to_owned());
        if index == 0 {
            let assistant = json!({
                "type": "message",
                "id": format!("{entry_id}-assistant"),
                "parentId": parent,
                "timestamp": "2027-01-01T00:00:00.000Z",
                "message": {
                    "role": "assistant",
                    "provider": "provider-from-file",
                    "model": "model-from-file",
                    "thinkingLevel": "medium",
                    "content": [],
                    "timestamp": timestamp,
                }
            });
            lines.push(assistant.to_string());
            parent = Some(format!("{entry_id}-assistant"));
        }
    }
    fs::write(path, lines.join("\n") + "\n").expect("write Pi session fixture");
}

fn pi_session_file(repo: &Path, name: &str, session_id: &str, prompts: &[(&str, i64, &str)]) -> PathBuf {
    let path = repo.join(name);
    write_pi_session(repo, &path, session_id, prompts);
    path
}

fn author_note(repo: &Path, commit: &str) -> Option<String> {
    let output = git_at(repo, &["notes", "--ref=refs/notes/authorship", "show", commit], &[]);
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn model_text(note: &str) -> Vec<String> {
    note.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|record| {
            let provider = record["provider"].as_str().unwrap_or_default();
            let model = record["model"].as_str().unwrap_or_default();
            (!model.is_empty()).then(
                || {
                    if provider.is_empty() { model.to_owned() } else { format!("{provider}/{model}") }
                },
            )
        })
        .collect()
}
