use super::*;

fn write_rollout(home: &Path, thread: &str, entries: &[Value]) {
    let directory = home.join("sessions").join("2027").join("01").join("01");
    fs::create_dir_all(&directory).expect("create Codex sessions directory");
    let path = directory.join(format!("rollout-2027-01-01T00-00-00-{thread}.jsonl"));
    let lines: Vec<String> = entries.iter().map(Value::to_string).collect();
    fs::write(path, lines.join("\n") + "\n").expect("write Codex rollout fixture");
}

fn session_meta(meta_id: &str, cwd: &Path, timestamp: &str) -> Value {
    json!({
        "type": "session_meta",
        "timestamp": timestamp,
        "payload": {
            "id": meta_id,
            "session_id": meta_id,
            "cwd": cwd.to_string_lossy(),
            "model_provider": "openai",
            "cli_version": "0.144.3"
        }
    })
}

fn turn_context(model: &str, effort: &str, cwd: &Path, timestamp: &str) -> Value {
    json!({
        "type": "turn_context",
        "timestamp": timestamp,
        "payload": {
            "model": model,
            "effort": effort,
            "cwd": cwd.to_string_lossy()
        }
    })
}

fn user_prompt(text: &str, timestamp: &str) -> Value {
    json!({
        "type": "event_msg",
        "timestamp": timestamp,
        "payload": {"type": "user_message", "message": text, "images": [], "local_images": [], "text_elements": []}
    })
}

fn function_call(call_id: &str, command: &str, timestamp: &str) -> Value {
    json!({
        "type": "response_item",
        "timestamp": timestamp,
        "payload": {
            "type": "function_call",
            "name": "exec_command",
            "call_id": call_id,
            "arguments": json!({"cmd": command}).to_string()
        }
    })
}

fn function_output(call_id: &str, output: &str, timestamp: &str) -> Value {
    json!({
        "type": "response_item",
        "timestamp": timestamp,
        "payload": {"type": "function_call_output", "call_id": call_id, "output": output}
    })
}

// A modern Codex `custom_tool_call` exec whose JS invocation embeds an exact
// JSON command object captures its latest turn model/effort and the user
// prompt window after the previous successful commit call, redacting secrets.
#[test]
fn codex_custom_exec_captures_prompt_window_and_model() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let home = tempfile::tempdir().expect("create Codex home");
    let thread = "019f5d5b-9f3b-7430-9f09-afae70c48957";
    let now = now_ms();
    let secret = "sk-ant-abcdefghijklmnopqrstuvwxyz123456";
    let arguments = json!({
        "cmd": "git add codex.txt && git commit -m 'codex change'",
        "workdir": repo.to_string_lossy(),
        "sandbox_permissions": "require_escalated"
    });
    let exec_input = format!("const r = await tools.exec_command({arguments}); text(r.output);");
    let entries = vec![
        session_meta(thread, repo, &iso_ms(now - 30_000)),
        user_prompt("abandoned codex prompt", &iso_ms(now - 25_000)),
        function_call("call_old", "git commit -m 'old'", &iso_ms(now - 20_000)),
        function_output(
            "call_old",
            "Chunk ID: old\nWall time: 0.1 seconds\nProcess exited with code 0\nOutput:\nok\n",
            &iso_ms(now - 19_000),
        ),
        turn_context("gpt-5.6-sol", "high", repo, &iso_ms(now - 18_000)),
        user_prompt(&format!("use {secret} and implement codex custom change"), &iso_ms(now - 10_000)),
        json!({
            "type": "response_item",
            "timestamp": iso_ms(now - 5_000),
            "payload": {
                "type": "custom_tool_call",
                "status": "completed",
                "name": "exec",
                "call_id": "call_active",
                "input": exec_input
            }
        }),
    ];
    write_rollout(home.path(), thread, &entries);

    stage_file(repo, "codex.txt", "codex\n");
    let home_arg = home.path().to_string_lossy().into_owned();
    let committed = commit_env(repo, &[("CODEX_THREAD_ID", thread), ("CODEX_HOME", &home_arg)], "codex change");
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    let prompts = prompt_note(repo, &commit).expect("Codex prompt note");
    assert!(prompts.contains("implement codex custom change"), "{prompts}");
    assert!(prompts.contains("[redacted]") && !prompts.contains(secret), "{prompts}");
    assert!(!prompts.contains("abandoned codex prompt"), "{prompts}");
    assert!(prompts.contains("\"harness\":\"codex\""), "{prompts}");
    assert!(prompts.contains(&format!("\"message_id\":\"codex:{thread}:line:")), "{prompts}");
    let authors = author_note(repo, &commit).expect("Codex author note");
    assert_eq!(model_text(&authors), vec!["openai/gpt-5.6-sol".to_owned()]);
    assert!(authors.contains("\"harness\":\"codex\""), "{authors}");
    assert!(authors.contains("\"session_id\":\"019f5d5b-9f3b-7430-9f09-afae70c48957\""), "{authors}");
    assert!(authors.contains("\"variant\":\"high\""), "{authors}");
    assert!(authors.contains(&format!("\"message_id\":\"codex:{thread}:call_active\"")), "{authors}");
}

// The older Codex `function_call` exec_command form captures the same way,
// while a rollout whose metadata id disagrees or whose session cwd is outside
// the repository is rejected without attributing the commit.
#[test]
fn codex_function_call_and_validation() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let home = tempfile::tempdir().expect("create Codex home");
    let now = now_ms();
    let home_arg = home.path().to_string_lossy().into_owned();

    let thread = "codex-function";
    let entries = vec![
        session_meta(thread, repo, &iso_ms(now - 30_000)),
        turn_context("gpt-5.6-codex", "medium", repo, &iso_ms(now - 20_000)),
        user_prompt("function call prompt", &iso_ms(now - 10_000)),
        function_call("call_function", "git commit -m 'function call'", &iso_ms(now - 5_000)),
    ];
    write_rollout(home.path(), thread, &entries);
    stage_file(repo, "function.txt", "function\n");
    let committed = commit_env(repo, &[("CODEX_THREAD_ID", thread), ("CODEX_HOME", &home_arg)], "function call");
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    assert!(prompt_note(repo, &commit).expect("old-form prompt note").contains("function call prompt"));
    assert_eq!(
        model_text(&author_note(repo, &commit).expect("old-form author note")),
        vec!["openai/gpt-5.6-codex".to_owned()]
    );

    let outside = tempfile::tempdir().expect("create outside directory");
    let outside_thread = "codex-outside";
    let entries = vec![
        session_meta(outside_thread, outside.path(), &iso_ms(now - 30_000)),
        turn_context("gpt-5.6-sol", "medium", outside.path(), &iso_ms(now - 20_000)),
        function_call("call_outside", "git commit -m 'outside'", &iso_ms(now - 5_000)),
    ];
    write_rollout(home.path(), outside_thread, &entries);
    stage_file(repo, "outside.txt", "outside\n");
    let committed = commit_env(repo, &[("CODEX_THREAD_ID", outside_thread), ("CODEX_HOME", &home_arg)], "outside");
    assert!(committed.status.success(), "{}", output_text(&committed));
    assert!(author_note(repo, &head(repo)).is_none(), "outside Codex cwd must not attribute");
    assert!(prompt_note(repo, &head(repo)).is_none());

    let mismatch_thread = "codex-mismatch";
    let entries = vec![
        session_meta("other-thread", repo, &iso_ms(now - 30_000)),
        turn_context("gpt-5.6-sol", "medium", repo, &iso_ms(now - 20_000)),
        function_call("call_mismatch", "git commit -m 'mismatch'", &iso_ms(now - 5_000)),
    ];
    write_rollout(home.path(), mismatch_thread, &entries);
    stage_file(repo, "mismatch.txt", "mismatch\n");
    let committed = commit_env(repo, &[("CODEX_THREAD_ID", mismatch_thread), ("CODEX_HOME", &home_arg)], "mismatch");
    assert!(committed.status.success(), "{}", output_text(&committed));
    assert!(author_note(repo, &head(repo)).is_none(), "mismatched Codex thread must not attribute");
    assert!(prompt_note(repo, &head(repo)).is_none());
}
