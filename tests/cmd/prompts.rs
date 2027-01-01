use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "prompts/authorship.rs"]
mod authorship;
#[path = "prompts/commit_capture.rs"]
mod commit_capture;
#[path = "prompts/defaults.rs"]
mod defaults;
#[path = "prompts/recall.rs"]
mod recall;
#[path = "prompts/workflows.rs"]
mod workflows;

const BASE_TIME: i64 = 1_700_000_000;

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn command_with_env(program: &str, directory: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(program);
    command.args(args).current_dir(directory);
    for (key, _) in env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG")
            || matches!(
                key.as_ref(),
                "OPENCODE"
                    | "OPENCODE_SESSION_ID"
                    | "CLAUDE_CONFIG_DIR"
                    | "CLAUDE_CODE_SESSION_ID"
                    | "CLAUDECODE"
                    | "PI_SESSION_ID"
                    | "PI_SESSION_FILE"
                    | "PI_PROVIDER"
                    | "PI_MODEL"
                    | "PI_REASONING_LEVEL"
                    | "PI_CODING_AGENT"
                    | "AI_AGENT"
                    | "CODEX_HOME"
                    | "CODEX_THREAD_ID"
                    | "GIT_FLOW_SESSION_ID"
                    | "GITFLOW_AUTHORSHIP_SKIP"
            )
        {
            command.env_remove(key.as_ref());
        }
    }
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().unwrap_or_else(|error| panic!("run {program} {args:?}: {error}"))
}

fn git_at(directory: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    command_with_env("git", directory, args, envs)
}

fn git_ok(directory: &Path, args: &[&str]) -> Output {
    let output = git_at(directory, args, &[]);
    assert!(output.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
    output
}

fn flow(directory: &Path, data_home: &Path, args: &[&str]) -> Output {
    command_with_env(
        env!("CARGO_BIN_EXE_git-flow"),
        directory,
        args,
        &[("XDG_DATA_HOME", data_home.to_str().expect("UTF-8 XDG_DATA_HOME"))],
    )
}

fn flow_ok(directory: &Path, data_home: &Path, args: &[&str]) -> Output {
    let output = flow(directory, data_home, args);
    assert!(
        output.status.success(),
        "git-flow {args:?} failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn output_text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn json_output(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("git-flow JSON output should be valid")
}

fn repository() -> TempDir {
    let directory = tempfile::tempdir().expect("create temporary repository");
    git_ok(directory.path(), &["init", "-q", "--initial-branch=main"]);
    git_ok(directory.path(), &["config", "user.name", "Prompt Test"]);
    git_ok(directory.path(), &["config", "user.email", "prompt-test@example.invalid"]);
    directory
}

fn head(directory: &Path) -> String {
    String::from_utf8_lossy(&git_ok(directory, &["rev-parse", "HEAD"]).stdout).trim().to_owned()
}

fn commit_at_time(directory: &Path, file: &str, contents: &str, message: &str, time: i64) -> String {
    fs::write(directory.join(file), contents).expect("write commit file");
    git_ok(directory, &["add", file]);
    let date = format!("{time} +0000");
    let output = git_at(
        directory,
        &["commit", "-q", "-m", message],
        &[("GIT_AUTHOR_DATE", date.as_str()), ("GIT_COMMITTER_DATE", date.as_str())],
    );
    assert!(output.status.success(), "git commit failed: {}", String::from_utf8_lossy(&output.stderr));
    head(directory)
}

fn prompt_note(directory: &Path, commit: &str) -> Option<String> {
    let output = git_at(directory, &["notes", "--ref=refs/notes/prompts", "show", commit], &[]);
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn notes_ref_exists(directory: &Path, reference: &str) -> bool {
    git_at(directory, &["show-ref", "--verify", "--quiet", reference], &[]).status.success()
}

fn record<'a>(result: &'a Value, commit: &str) -> &'a Value {
    result["commits"]
        .as_array()
        .expect("commits array")
        .iter()
        .find(|record| record["id"] == commit)
        .unwrap_or_else(|| panic!("commit {commit} missing from recall output"))
}

struct PromptDb {
    home: TempDir,
    connection: Connection,
    directory: String,
}

impl PromptDb {
    fn new(repo: &Path) -> Self {
        let home = tempfile::tempdir().expect("create XDG_DATA_HOME");
        let opencode = home.path().join("opencode");
        fs::create_dir_all(&opencode).expect("create OpenCode data directory");
        let connection = Connection::open(opencode.join("opencode.db")).expect("create OpenCode fixture DB");
        connection
            .execute_batch(
                "CREATE TABLE project (id TEXT PRIMARY KEY, worktree TEXT NOT NULL);
                 CREATE TABLE project_directory (project_id TEXT NOT NULL, directory TEXT NOT NULL);
                 CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, parent_id TEXT, directory TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL);
                 CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
                 CREATE TABLE session_part (message_id TEXT NOT NULL, session_id TEXT NOT NULL, ordinal INTEGER NOT NULL, type TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL, PRIMARY KEY(message_id, ordinal));",
            )
            .expect("create OpenCode fixture tables");
        let directory = repo.to_string_lossy().into_owned();
        connection
            .execute("INSERT INTO project (id, worktree) VALUES (?1, ?2)", params!["project-1", directory])
            .expect("insert project");
        Self { home, connection, directory }
    }

    fn session(&self, id: &str, parent: Option<&str>) {
        self.connection
            .execute(
                "INSERT INTO session_v2 (id, project_id, parent_id, directory, time_created, time_updated) VALUES (?1, 'project-1', ?2, ?3, 0, 0)",
                params![id, parent, self.directory],
            )
            .expect("insert session");
    }

    fn session_in(&self, id: &str, parent: Option<&str>, directory: &Path) {
        self.connection
            .execute(
                "INSERT INTO session_v2 (id, project_id, parent_id, directory, time_created, time_updated) VALUES (?1, 'project-1', ?2, ?3, 0, 0)",
                params![id, parent, directory.to_string_lossy()],
            )
            .expect("insert session");
    }

    fn prompt(&self, session: &str, id: &str, seq: i64, time_ms: i64, text: &str) {
        let data = json!({ "type": "user", "text": text });
        self.connection
            .execute(
                "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) VALUES (?1, ?2, 'user', ?3, ?4, ?4, ?5)",
                params![id, session, seq, time_ms, data.to_string()],
            )
            .expect("insert prompt");
    }

    fn assistant(&self, session: &str, id: &str, provider: &str, model: &str, variant: &str, agent: &str) {
        let data = json!({
            "type": "assistant",
            "agent": agent,
            "model": { "providerID": provider, "id": model, "variant": variant }
        });
        self.connection
            .execute(
                "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) VALUES (?1, ?2, 'assistant', 0, 0, 0, ?3)",
                params![id, session, data.to_string()],
            )
            .expect("insert assistant message");
    }

    fn data_home(&self) -> &Path {
        self.home.path()
    }

    #[expect(clippy::too_many_arguments)]
    fn shell(
        &self,
        session: &str,
        message_id: &str,
        start_ms: i64,
        end_ms: i64,
        command: &str,
        exit: i64,
        output: &str,
    ) {
        self.shell_in(session, message_id, Path::new(&self.directory), start_ms, end_ms, command, exit, output);
    }

    #[expect(clippy::too_many_arguments)]
    fn shell_in(
        &self,
        session: &str,
        message_id: &str,
        workdir: &Path,
        start_ms: i64,
        end_ms: i64,
        command: &str,
        exit: i64,
        output: &str,
    ) {
        let data = json!({
            "type": "tool",
            "id": format!("call_{message_id}"),
            "name": "shell",
            "state": {
                "status": "completed",
                "input": { "command": command, "workdir": workdir.to_string_lossy() },
                "content": [{ "type": "text", "text": output }],
                "metadata": { "exit": exit }
            },
            "time": { "created": start_ms, "ran": start_ms, "completed": end_ms }
        });
        self.connection
            .execute(
                "INSERT INTO session_part (message_id, session_id, ordinal, type, time_created, time_updated, data) VALUES (?1, ?2, 0, 'tool', ?3, ?4, ?5)",
                params![message_id, session, start_ms, end_ms, data.to_string()],
            )
            .expect("insert shell call");
    }

    fn close(self) -> TempDir {
        drop(self.connection);
        self.home
    }
}

// Prompt notes are local-only provenance: plain recall derives and shows
// prompts when recording is enabled, --prompts also reads stored notes when it
// is disabled, display is capped at 4 KiB, and --full lifts the display cap.
fn temp_dir() -> TempDir {
    tempfile::tempdir().expect("create temporary directory")
}
