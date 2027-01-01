use super::*;

fn json_models(record: &Value) -> Vec<String> {
    record
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn update_shell_output(home: &Path, message_id: &str, output: &str) {
    let connection = Connection::open(home.join("opencode").join("opencode.db")).expect("reopen OpenCode fixture");
    connection
        .execute(
            "UPDATE session_part SET data = json_set(data, '$.state.output', ?1) WHERE message_id = ?2",
            params![output, message_id],
        )
        .expect("update shell output");
}

// Exact OpenCode sessions attribute their own prompt and model even while two
// sessions overlap in the same repo/worktree. Historical derivation without
// exact commit-output evidence must not guess from time overlap, an explicit
// session request never falls back to another session, and exact output
// evidence still selects the right session.
#[test]
fn opencode_exact_sessions_overlap_without_cross_attribution() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let base = now_ms();
    let db = PromptDb::new(repo);
    db.session("ses_a", None);
    db.session("ses_b", None);
    db.session("ses_c", None);
    db.prompt("ses_a", "msg_prompt_a", 1, base - 65_000, "prompt A");
    db.prompt("ses_b", "msg_prompt_b", 1, base - 65_000, "prompt B");
    db.assistant("ses_a", "msg_call_a", "openai", "model-a", "medium", "build");
    db.assistant("ses_b", "msg_call_b", "anthropic", "model-b", "medium", "build");
    db.shell("ses_a", "msg_call_a", base - 60_000, base + 300_000, "git commit -m 'from A'", 0, "");
    db.shell("ses_b", "msg_call_b", base - 50_000, base + 300_000, "git commit -m 'from B'", 0, "");
    let home = db.close();

    stage_file(repo, "a.txt", "a\n");
    let committed_a = commit_env(
        repo,
        &[("OPENCODE_SESSION_ID", "ses_a"), ("XDG_DATA_HOME", home.path().to_str().expect("home"))],
        "from A",
    );
    assert!(committed_a.status.success(), "{}", output_text(&committed_a));
    let commit_a = head(repo);
    let prompts_a = prompt_note(repo, &commit_a).expect("A prompt note");
    assert!(prompts_a.contains("prompt A") && !prompts_a.contains("prompt B"), "{prompts_a}");
    let authors_a = author_note(repo, &commit_a).expect("A author note");
    assert_eq!(model_text(&authors_a), vec!["openai/model-a".to_owned()]);
    assert!(authors_a.contains("\"session_id\":\"ses_a\""), "{authors_a}");

    stage_file(repo, "b.txt", "b\n");
    let committed_b = commit_env(
        repo,
        &[("OPENCODE_SESSION_ID", "ses_b"), ("XDG_DATA_HOME", home.path().to_str().expect("home"))],
        "from B",
    );
    assert!(committed_b.status.success(), "{}", output_text(&committed_b));
    let commit_b = head(repo);
    let prompts_b = prompt_note(repo, &commit_b).expect("B prompt note");
    assert!(prompts_b.contains("prompt B") && !prompts_b.contains("prompt A"), "{prompts_b}");
    assert_eq!(model_text(&author_note(repo, &commit_b).expect("B author note")), vec!["anthropic/model-b".to_owned()]);

    let env_none = [("XDG_DATA_HOME", home.path().to_str().expect("home"))];
    stage_file(repo, "c.txt", "c\n");
    let committed_c = command_with_env("git", repo, &["commit", "-q", "--no-verify", "-m", "from C"], &env_none);
    assert!(committed_c.status.success(), "{}", output_text(&committed_c));
    let commit_c = head(repo);
    assert!(prompt_note(repo, &commit_c).is_none());
    assert!(author_note(repo, &commit_c).is_none());
    let recalled_c = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--authorship", "--commit", &commit_c, "--format", "json", "--max-bytes", "0"],
    ));
    let record_c = record(&recalled_c, &commit_c);
    assert!(record_c.get("prompts").is_none(), "overlap must not invent prompts: {record_c}");
    assert!(json_models(record_c).is_empty(), "overlap must not invent models: {record_c}");

    stage_file(repo, "d.txt", "d\n");
    let committed_d = command_with_env("git", repo, &["commit", "-q", "--no-verify", "-m", "from D"], &env_none);
    assert!(committed_d.status.success(), "{}", output_text(&committed_d));
    let commit_d = head(repo);
    stage_file(repo, "e.txt", "e\n");
    let committed_e = command_with_env("git", repo, &["commit", "-q", "--no-verify", "-m", "from E"], &env_none);
    assert!(committed_e.status.success(), "{}", output_text(&committed_e));
    let commit_e = head(repo);
    update_shell_output(home.path(), "msg_call_b", &format!("[main {}] from E", &commit_e[..7]));
    let recalled_e = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--authorship", "--commit", &commit_e, "--format", "json", "--max-bytes", "0"],
    ));
    let record_e = record(&recalled_e, &commit_e);
    assert_eq!(record_e["prompts"], json!(["prompt B"]), "{record_e}");
    assert_eq!(json_models(record_e), vec!["anthropic/model-b".to_owned()]);

    stage_file(repo, "g.txt", "g\n");
    let committed_g = commit_env(
        repo,
        &[("OPENCODE_SESSION_ID", "ses_c"), ("XDG_DATA_HOME", home.path().to_str().expect("home"))],
        "from C session",
    );
    assert!(committed_g.status.success(), "{}", output_text(&committed_g));
    let commit_g = head(repo);
    assert!(author_note(repo, &commit_g).is_none(), "explicit session must not fall back to A/B");
    assert!(prompt_note(repo, &commit_g).is_none(), "explicit session has no prompts of its own");
    let _ = commit_d;
}

// OpenCode child sessions inherit the root session's user instructions. A
// child-produced commit must retain that context without borrowing the model
// or prompts of an unrelated session in the same repository.
#[test]
fn opencode_child_commit_captures_root_session_prompts() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let base = now_ms();
    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.session("ses_child", Some("ses_root"));
    db.session("ses_other", None);
    db.prompt("ses_root", "msg_root_prompt", 1, base - 10_000, "root instruction");
    db.prompt("ses_other", "msg_other_prompt", 1, base - 10_000, "unrelated instruction");
    db.assistant("ses_child", "msg_child_call", "openai", "child-model", "medium", "build");
    db.shell("ses_child", "msg_child_call", base - 5_000, base + 60_000, "git commit -m child", 0, "");
    let home = db.close();

    stage_file(repo, "child.txt", "child\n");
    let committed = commit_env(
        repo,
        &[("OPENCODE_SESSION_ID", "ses_child"), ("XDG_DATA_HOME", home.path().to_str().expect("home"))],
        "child change",
    );
    assert!(committed.status.success(), "child commit failed: {}", output_text(&committed));
    let commit = head(repo);
    let prompts = prompt_note(repo, &commit).expect("root session prompt must be attached");
    assert!(prompts.contains("root instruction"), "{prompts}");
    assert!(!prompts.contains("unrelated instruction"), "{prompts}");
    assert!(prompts.contains("\"session_id\":\"ses_root\""), "{prompts}");
    assert_eq!(model_text(&author_note(repo, &commit).expect("child authorship")), vec!["openai/child-model"]);
}
