use super::*;

fn write_jsonl(path: &Path, entries: &[Value]) {
    fs::create_dir_all(path.parent().expect("session parent")).expect("create session directory");
    let lines: Vec<String> = entries.iter().map(Value::to_string).collect();
    fs::write(path, lines.join("\n") + "\n").expect("write Claude session fixture");
}

// An exact Claude Code session captures the root transcript's prompt window
// while taking the model from the in-flight subagent call that made the commit.
// Abandoned prompts before the previous completed commit call and prompts from
// non-repository cwds are excluded.
#[test]
fn claude_exact_session_captures_root_prompts_and_subagent_model() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let config = tempfile::tempdir().expect("create Claude config directory");
    let projects = config.path().join("projects").join("-repo");
    let now = now_ms();
    let session = "claude-session-1";
    let repo_text = repo.to_string_lossy().into_owned();
    let outside = tempfile::tempdir().expect("create outside directory");
    let outside_text = outside.path().to_string_lossy().into_owned();
    let secret = "sk-ant-abcdefghijklmnopqrstuvwxyz123456";
    let entries = vec![
        json!({
            "type": "user", "sessionId": session, "cwd": repo_text, "uuid": "prompt-old",
            "timestamp": iso_ms(now - 25_000), "isSidechain": false,
            "message": {"role": "user", "content": "abandoned prompt"}
        }),
        json!({
            "type": "assistant", "sessionId": session, "cwd": repo_text, "uuid": "assistant-old",
            "timestamp": iso_ms(now - 20_000), "isSidechain": false,
            "message": {"role": "assistant", "model": "claude-cold", "content": [{
                "type": "tool_use", "id": "toolu_old", "name": "Bash",
                "input": {"command": "git commit -m 'old'", "description": "Old commit"}
            }]}
        }),
        json!({
            "type": "user", "sessionId": session, "cwd": repo_text, "uuid": "result-old",
            "timestamp": iso_ms(now - 19_000), "isSidechain": false,
            "toolUseResult": {"stdout": "ok", "interrupted": false},
            "message": {"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "toolu_old", "content": "ok"
            }]}
        }),
        json!({
            "type": "user", "sessionId": session, "cwd": outside_text, "uuid": "prompt-outside",
            "timestamp": iso_ms(now - 15_000), "isSidechain": false,
            "message": {"role": "user", "content": "outside prompt"}
        }),
        json!({
            "type": "user", "sessionId": session, "cwd": repo_text, "uuid": "prompt-current",
            "timestamp": iso_ms(now - 10_000), "isSidechain": false,
            "promptSource": "typed",
            "message": {"role": "user", "content": format!("use {secret} and implement claude change")}
        }),
    ];
    write_jsonl(&projects.join(format!("{session}.jsonl")), &entries);
    let subagent = vec![json!({
        "type": "assistant", "sessionId": session, "cwd": repo_text, "uuid": "assistant-child",
        "timestamp": iso_ms(now - 5_000), "isSidechain": true,
        "message": {"role": "assistant", "model": "claude-haiku-4-5-20251001", "content": [{
            "type": "tool_use", "id": "toolu_active", "name": "Bash",
            "input": {"command": "git add change.txt && git commit -m 'claude change'", "description": "Commit"}
        }]}
    })];
    write_jsonl(&projects.join(session).join("subagents").join("agent-child.jsonl"), &subagent);

    stage_file(repo, "claude.txt", "claude\n");
    let config_arg = config.path().to_string_lossy().into_owned();
    let committed = commit_env(
        repo,
        &[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", session), ("CLAUDE_CONFIG_DIR", &config_arg)],
        "claude change",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    let prompts = prompt_note(repo, &commit).expect("Claude prompt note");
    assert!(prompts.contains("implement claude change"), "{prompts}");
    assert!(prompts.contains("[redacted]") && !prompts.contains(secret), "{prompts}");
    assert!(!prompts.contains("abandoned prompt"), "{prompts}");
    assert!(!prompts.contains("outside prompt"), "{prompts}");
    assert!(prompts.contains("\"harness\":\"claude\""), "{prompts}");
    assert!(prompts.contains("\"message_id\":\"claude:claude-session-1:prompt-current\""), "{prompts}");
    let authors = author_note(repo, &commit).expect("Claude author note");
    assert_eq!(model_text(&authors), vec!["anthropic/claude-haiku-4-5-20251001".to_owned()]);
    assert!(authors.contains("\"harness\":\"claude\""), "{authors}");
    assert!(authors.contains("\"session_id\":\"claude-session-1\""), "{authors}");
    assert!(authors.contains("\"message_id\":\"claude:claude-session-1:assistant-child\""), "{authors}");
}

// Claude transcripts with a mismatched session id, a cwd outside the
// repository, or no in-flight commit call fail open without attribution even
// though the identified session satisfies enforcement.
#[test]
fn claude_capture_rejects_mismatched_or_completed_sessions() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let config = tempfile::tempdir().expect("create Claude config directory");
    let projects = config.path().join("projects").join("-repo");
    let config_arg = config.path().to_string_lossy().into_owned();
    let now = now_ms();
    let outside = tempfile::tempdir().expect("create outside directory");

    let mismatched = "claude-mismatch";
    let entries = vec![json!({
        "type": "assistant", "sessionId": "other-session", "cwd": repo.to_string_lossy(),
        "uuid": "assistant-mismatch", "timestamp": iso_ms(now - 5_000),
        "message": {"role": "assistant", "model": "claude-other", "content": [{
            "type": "tool_use", "id": "toolu_mismatch", "name": "Bash",
            "input": {"command": "git commit -m 'mismatch'"}
        }]}
    })];
    write_jsonl(&projects.join(format!("{mismatched}.jsonl")), &entries);
    stage_file(repo, "mismatch.txt", "mismatch\n");
    let committed = commit_env(
        repo,
        &[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", mismatched), ("CLAUDE_CONFIG_DIR", &config_arg)],
        "mismatch",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    assert!(author_note(repo, &head(repo)).is_none(), "mismatched session must not attribute");
    assert!(prompt_note(repo, &head(repo)).is_none());

    let outside_session = "claude-outside";
    let entries = vec![json!({
        "type": "assistant", "sessionId": outside_session, "cwd": outside.path().to_string_lossy(),
        "uuid": "assistant-outside", "timestamp": iso_ms(now - 5_000),
        "message": {"role": "assistant", "model": "claude-outside", "content": [{
            "type": "tool_use", "id": "toolu_outside", "name": "Bash",
            "input": {"command": "git commit -m 'outside'"}
        }]}
    })];
    write_jsonl(&projects.join(format!("{outside_session}.jsonl")), &entries);
    stage_file(repo, "outside.txt", "outside\n");
    let committed = commit_env(
        repo,
        &[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", outside_session), ("CLAUDE_CONFIG_DIR", &config_arg)],
        "outside",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    assert!(author_note(repo, &head(repo)).is_none(), "outside cwd must not attribute");
    assert!(prompt_note(repo, &head(repo)).is_none());

    let completed = "claude-completed";
    let entries = vec![
        json!({
            "type": "assistant", "sessionId": completed, "cwd": repo.to_string_lossy(),
            "uuid": "assistant-completed", "timestamp": iso_ms(now - 5_000),
            "message": {"role": "assistant", "model": "claude-completed", "content": [{
                "type": "tool_use", "id": "toolu_completed", "name": "Bash",
                "input": {"command": "git commit -m 'completed'"}
            }]}
        }),
        json!({
            "type": "user", "sessionId": completed, "cwd": repo.to_string_lossy(), "uuid": "result-completed",
            "timestamp": iso_ms(now - 4_000), "toolUseResult": {"stdout": "ok"},
            "message": {"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "toolu_completed", "content": "ok"
            }]}
        }),
    ];
    write_jsonl(&projects.join(format!("{completed}.jsonl")), &entries);
    stage_file(repo, "completed.txt", "completed\n");
    let committed = commit_env(
        repo,
        &[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", completed), ("CLAUDE_CONFIG_DIR", &config_arg)],
        "completed",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    assert!(author_note(repo, &head(repo)).is_none(), "completed call is not in flight");
    assert!(prompt_note(repo, &head(repo)).is_none());
}
