use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, params};
use serde_json::json;

use super::support::{git_flow_with_env, initialize, repository};

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

fn json_value(text: &str) -> serde_json::Value {
    serde_json::from_str(text).expect("valid JSON output")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

fn now_seconds() -> i64 {
    now_ms() / 1_000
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

fn isolated_env(home: &Path) -> Vec<(String, String)> {
    vec![
        ("HOME".to_owned(), home.to_string_lossy().into_owned()),
        ("XDG_DATA_HOME".to_owned(), home.join(".local/share").to_string_lossy().into_owned()),
        ("CLAUDE_CONFIG_DIR".to_owned(), home.join(".claude").to_string_lossy().into_owned()),
        ("CODEX_HOME".to_owned(), home.join(".codex").to_string_lossy().into_owned()),
    ]
}

fn flow_with_env(directory: &Path, home: &Path, args: &[&str]) -> Output {
    let env = isolated_env(home);
    let refs = env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect::<Vec<_>>();
    git_flow_with_env(directory, args, &refs)
}

fn main_worktree(value: &serde_json::Value) -> &serde_json::Value {
    if let Some(entries) = value["worktrees"].as_array() {
        return entries.iter().find(|entry| entry["main"] == true).expect("main worktree");
    }
    value["worktrees"]["entries"]
        .as_array()
        .expect("status worktrees")
        .iter()
        .find(|entry| entry["main"] == true)
        .expect("status main worktree")
}

fn agents_of(worktree: &serde_json::Value) -> Vec<serde_json::Value> {
    worktree["agents"].as_array().cloned().unwrap_or_default()
}

fn find_agent<'a>(agents: &'a [serde_json::Value], harness: &str, session_id: &str) -> Option<&'a serde_json::Value> {
    agents.iter().find(|agent| agent["harness"] == harness && agent["session_id"] == session_id)
}

// A freshly edited nested ignored build output is recent worktree activity
// even though `git status` does not report it and no agent registered. Both
// public commands must surface the same detector result.
#[test]
fn status_and_agents_list_detect_recent_nested_worktree_change() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let start = now_seconds();
    let nested = repo.join("target/debug/out.txt");
    fs::create_dir_all(nested.parent().expect("nested parent")).expect("create nested build dir");
    fs::write(&nested, "built\n").expect("write nested build output");

    let status = json_value(&ok(&flow_with_env(repo, home.path(), &["status", "--json"])));
    let listed = json_value(&ok(&flow_with_env(repo, home.path(), &["agents", "list", "--json"])));
    for (label, value) in [("status", &status), ("agents list", &listed)] {
        let worktree = main_worktree(value);
        let recent = worktree["recent_activity_at"]
            .as_i64()
            .unwrap_or_else(|| panic!("{label} should report recent nested activity: {worktree}"));
        assert!((start - 2..=now_seconds()).contains(&recent), "{label} recent activity time: {worktree}");
        assert!(agents_of(worktree).is_empty(), "{label} should not invent agents from file activity: {worktree}");
    }
}

// An old uncommitted diff is worktree state, not recent activity. If every
// filesystem timestamp and the HEAD reflog are older than the window, a dirty
// tree alone must not be reported as work happening now.
#[cfg(unix)]
#[test]
fn old_dirty_diff_without_recent_evidence_is_not_recent_activity() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let old = now_seconds() - 3_600;
    let touch = Command::new("find")
        .args([".", "-path", "./.git", "-prune", "-o", "-exec", "touch", "-d", &format!("@{old}"), "{}", "+"])
        .current_dir(repo)
        .output()
        .expect("run touch backdate");
    assert!(touch.status.success(), "backdate worktree files: {}", String::from_utf8_lossy(&touch.stderr));
    backdate_head_reflog(repo, old);
    fs::write(repo.join("README.md"), "old dirty change\n").expect("modify tracked file");
    assert!(
        Command::new("touch")
            .args(["-d", &format!("@{old}"), "README.md"])
            .current_dir(repo)
            .status()
            .expect("touch README")
            .success()
    );
    let _ = fs::remove_file(repo.join(".git/gitflow/activity.json"));

    let status = json_value(&ok(&flow_with_env(repo, home.path(), &["status", "--json"])));
    let worktree = main_worktree(&status);
    assert_eq!(worktree["changed_files"].as_i64(), Some(1), "diff remains visible as state: {worktree}");
    assert!(worktree["recent_activity_at"].is_null(), "old diff alone is not recent activity: {worktree}");
}

#[cfg(unix)]
fn backdate_head_reflog(repo: &Path, timestamp: i64) {
    let path = repo.join(".git/logs/HEAD");
    let contents = fs::read_to_string(&path).expect("read HEAD reflog");
    let mut rewritten = String::new();
    for line in contents.lines() {
        if let Some((metadata, message)) = line.split_once('\t') {
            let mut fields = metadata.split_whitespace().collect::<Vec<_>>();
            if fields.len() >= 2 {
                let index = fields.len() - 2;
                fields[index] = Box::leak(timestamp.to_string().into_boxed_str()) as &str;
                rewritten.push_str(&fields.join(" "));
                rewritten.push('\t');
                rewritten.push_str(message);
                rewritten.push('\n');
                continue;
            }
        }
        rewritten.push_str(line);
        rewritten.push('\n');
    }
    fs::write(path, rewritten).expect("backdate HEAD reflog");
}

// Claude Code root and subagent transcripts are local JSONL evidence. A
// session that nobody registered should still be detected in the worktree it
// ran in, with its observed model and parent link for the subagent.
#[test]
fn detects_claude_sessions_and_subagents_from_jsonl() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let project = home.path().join(".claude/projects/project");
    let root_file = project.join("claude-root.jsonl");
    let subagent_file = project.join("claude-root/subagents/agent-1.jsonl");
    fs::create_dir_all(subagent_file.parent().expect("subagent parent")).expect("create claude dirs");
    let now = iso_ms(now_ms());
    let repo_text = repo.to_string_lossy();
    fs::write(
        &root_file,
        [
            json!({"type":"user","sessionId":"claude-root","timestamp":now,"cwd":repo_text}).to_string(),
            json!({"type":"assistant","sessionId":"claude-root","timestamp":now,"cwd":repo_text,"message":{"model":"claude-root-model","role":"assistant","content":[]}}).to_string(),
        ]
        .join("\n"),
    )
    .expect("write claude root transcript");
    fs::write(
        &subagent_file,
        json!({"type":"assistant","sessionId":"claude-root","isSidechain":true,"timestamp":now,"cwd":repo_text,"message":{"model":"claude-sub-model","role":"assistant","content":[]}})
            .to_string(),
    )
    .expect("write claude subagent transcript");

    let listed = json_value(&ok(&flow_with_env(repo, home.path(), &["agents", "list", "--json"])));
    let agents = agents_of(main_worktree(&listed));
    let root = find_agent(&agents, "claude", "claude-root").expect("claude root agent");
    assert!(root["model"].as_str().is_some_and(|model| model.contains("claude-root-model")), "root model: {root}");
    let subagent = agents
        .iter()
        .find(|agent| agent["harness"] == "claude" && agent["parent_session_id"] == "claude-root")
        .expect("claude subagent agent");
    assert!(
        subagent["model"].as_str().is_some_and(|model| model.contains("claude-sub-model")),
        "subagent model: {subagent}"
    );
}

// Codex rollout JSONL and Pi session JSONL carry the same minimum facts:
// session id, cwd, latest timestamp, and model in use at that activity.
#[test]
fn detects_codex_and_pi_sessions_from_jsonl() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let now = iso_ms(now_ms());
    let repo_text = repo.to_string_lossy();

    let codex_file = home.path().join(".codex/sessions/2027/01/01/rollout-2027-01-01T00-00-00-thread-codex.jsonl");
    fs::create_dir_all(codex_file.parent().expect("codex parent")).expect("create codex dir");
    fs::write(
        &codex_file,
        [
            json!({"timestamp":now,"type":"session_meta","payload":{"id":"thread-codex","cwd":repo_text,"model_provider":"openai"}}).to_string(),
            json!({"timestamp":now,"type":"turn_context","payload":{"model":"codex-test-model","cwd":repo_text}}).to_string(),
        ]
        .join("\n"),
    )
    .expect("write codex rollout");

    let pi_file = home.path().join(".pi/agent/sessions/project/2027-01-01T00-00-00_pi-session.jsonl");
    fs::create_dir_all(pi_file.parent().expect("pi parent")).expect("create pi dir");
    fs::write(
        &pi_file,
        [
            json!({"type":"session","version":3,"id":"pi-session","timestamp":"2027-01-01T00:00:00.000Z","cwd":repo_text}).to_string(),
            json!({"type":"model_change","id":"m1","parentId":null,"timestamp":now,"provider":"test-provider","modelId":"pi-test-model"}).to_string(),
            json!({"type":"message","id":"a1","parentId":"m1","timestamp":now,"message":{"role":"assistant","provider":"test-provider","model":"pi-test-model","content":[]}}).to_string(),
        ]
        .join("\n"),
    )
    .expect("write pi session");

    let listed = json_value(&ok(&flow_with_env(repo, home.path(), &["agents", "list", "--json"])));
    let agents = agents_of(main_worktree(&listed));
    let codex = find_agent(&agents, "codex", "thread-codex").expect("codex agent");
    assert!(codex["model"].as_str().is_some_and(|model| model.contains("codex-test-model")), "codex model: {codex}");
    let pi = find_agent(&agents, "pi", "pi-session").expect("pi agent");
    assert!(pi["model"].as_str().is_some_and(|model| model.contains("pi-test-model")), "pi model: {pi}");
}

// OpenCode sessions and child sessions are read from the local SQLite store.
// The detector should use the latest assistant model and shell workdir rather
// than any registered model string.
#[test]
fn detects_opencode_sessions_and_children_from_sqlite() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let data_home = home.path().join(".local/share");
    let db_dir = data_home.join("opencode");
    fs::create_dir_all(&db_dir).expect("create opencode data dir");
    let connection = Connection::open(db_dir.join("opencode.db")).expect("create opencode fixture DB");
    connection
        .execute_batch(
            "CREATE TABLE project (id TEXT PRIMARY KEY, worktree TEXT NOT NULL);
             CREATE TABLE project_directory (project_id TEXT NOT NULL, directory TEXT NOT NULL);
             CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, parent_id TEXT, directory TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, model TEXT, agent TEXT);
             CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
             CREATE TABLE session_part (message_id TEXT NOT NULL, session_id TEXT NOT NULL, ordinal INTEGER NOT NULL, type TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL, PRIMARY KEY(message_id, ordinal));",
        )
        .expect("create opencode fixture tables");
    let repo_text = repo.to_string_lossy().into_owned();
    let subdir = repo.join("sub");
    fs::create_dir_all(&subdir).expect("create subdir");
    let subdir_text = subdir.to_string_lossy().into_owned();
    connection
        .execute(
            "INSERT INTO session_v2 (id, project_id, parent_id, directory, time_created, time_updated) VALUES ('ses-root', 'project-1', NULL, ?1, 0, 0)",
            params![repo_text],
        )
        .expect("insert root session");
    connection
        .execute(
            "INSERT INTO session_v2 (id, project_id, parent_id, directory, time_created, time_updated) VALUES ('ses-child', 'project-1', 'ses-root', ?1, 0, 0)",
            params![subdir_text],
        )
        .expect("insert child session");
    let now = now_ms();
    let root_data = json!({"type":"assistant","agent":"build","model":{"providerID":"test-provider","id":"opencode-root-model","variant":"max"}}).to_string();
    let child_data = json!({"type":"assistant","agent":"build","model":{"providerID":"test-provider","id":"opencode-child-model","variant":"max"}}).to_string();
    connection
        .execute(
            "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) VALUES ('msg-root', 'ses-root', 'assistant', 1, ?1, ?1, ?2)",
            params![now, root_data],
        )
        .expect("insert root message");
    connection
        .execute(
            "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) VALUES ('msg-child', 'ses-child', 'assistant', 1, ?1, ?1, ?2)",
            params![now, child_data],
        )
        .expect("insert child message");
    let shell_data = json!({
        "type":"tool",
        "id":"call-root",
        "name":"shell",
        "state":{"status":"completed","input":{"command":"true","workdir":subdir_text},"metadata":{"exit":0}},
        "time":{"created":now,"ran":now,"completed":now}
    })
    .to_string();
    connection
        .execute(
            "INSERT INTO session_part (message_id, session_id, ordinal, type, time_created, time_updated, data) VALUES ('msg-root', 'ses-root', 0, 'tool', ?1, ?1, ?2)",
            params![now, shell_data],
        )
        .expect("insert shell part");
    drop(connection);

    let listed = json_value(&ok(&flow_with_env(repo, home.path(), &["agents", "list", "--json"])));
    let agents = agents_of(main_worktree(&listed));
    let root = find_agent(&agents, "opencode", "ses-root").expect("opencode root agent");
    assert!(root["model"].as_str().is_some_and(|model| model.contains("opencode-root-model")), "root model: {root}");
    let child = find_agent(&agents, "opencode", "ses-child").expect("opencode child agent");
    assert_eq!(child["parent_session_id"], "ses-root");
    assert!(
        child["model"].as_str().is_some_and(|model| model.contains("opencode-child-model")),
        "child model: {child}"
    );
}

// Parallel status and agents-list calls are the normal agent workflow. They
// should all succeed, agree on detected activity, and share the clone-local
// cache instead of each inventing a separate view.
#[test]
fn parallel_status_and_agents_list_calls_share_detected_activity() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let project = home.path().join(".claude/projects/project");
    fs::create_dir_all(&project).expect("create claude project");
    let now = iso_ms(now_ms());
    fs::write(
        project.join("parallel.jsonl"),
        json!({"type":"assistant","sessionId":"parallel-session","timestamp":now,"cwd":repo.to_string_lossy(),"message":{"model":"parallel-model","role":"assistant","content":[]}})
            .to_string(),
    )
    .expect("write parallel claude session");

    let env = isolated_env(home.path());
    let mut children = Vec::new();
    for index in 0..6 {
        let args: &[&str] = if index % 2 == 0 { &["status", "--json"] } else { &["agents", "list", "--json"] };
        let mut command = Command::new(env!("CARGO_BIN_EXE_git-flow"));
        command.args(args).current_dir(repo).stdout(Stdio::piped()).stderr(Stdio::piped());
        command.env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" });
        command.env("GIT_CONFIG_SYSTEM", if cfg!(windows) { "NUL" } else { "/dev/null" });
        command.env_remove("COLUMNS");
        for (key, value) in &env {
            command.env(key, value);
        }
        children.push(command.spawn().expect("spawn parallel git-flow"));
    }
    for child in children {
        let output = child.wait_with_output().expect("wait parallel git-flow");
        assert!(output.status.success(), "parallel detector call failed: {}", text(&output));
        let value = json_value(&String::from_utf8_lossy(&output.stdout));
        let agents = agents_of(main_worktree(&value));
        let agent = find_agent(&agents, "claude", "parallel-session").expect("parallel detected agent");
        assert!(
            agent["model"].as_str().is_some_and(|model| model.contains("parallel-model")),
            "parallel model: {agent}"
        );
    }
    let cache = repo.join(".git/gitflow/activity.json");
    assert!(cache.is_file(), "parallel calls should populate shared activity cache");
}

// A harness process whose cwd is inside a worktree is positive evidence even
// before its session store has a recent entry. This Linux-only check uses a
// renamed sleep binary as a stand-in harness process.
#[cfg(target_os = "linux")]
#[test]
fn detects_harness_process_in_worktree() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    let home = tempfile::tempdir().expect("isolated home");
    let bin = home.path().join("bin");
    fs::create_dir_all(&bin).expect("create fake harness bin");
    let fake = bin.join("opencode");
    fs::copy("/bin/sleep", &fake).expect("copy sleep as fake opencode");
    let mut child = Command::new(&fake)
        .arg("30")
        .current_dir(repo)
        .envs(isolated_env(home.path()))
        .spawn()
        .expect("spawn fake opencode process");
    let result = flow_with_env(repo, home.path(), &["agents", "list", "--json"]);
    let listed = json_value(&ok(&result));
    let agents = agents_of(main_worktree(&listed));
    let observed_pid = i64::try_from(child.id()).expect("child pid");
    let _ = child.kill();
    let _ = child.wait();
    let process = agents
        .iter()
        .find(|agent| agent["harness"] == "opencode" && agent["evidence"] == "process" && agent["pid"] == observed_pid)
        .expect("process agent");
    assert!(process["pid"].as_i64().is_some());
}
