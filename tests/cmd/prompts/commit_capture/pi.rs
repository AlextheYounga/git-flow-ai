use super::*;

// Pi's exact session id/file and shell model environment are captured at
// commit time, the session file is validated against the repo cwd, prompt text
// is redacted before persistence, and message ids are session-scoped.
#[test]
fn pi_exact_session_captures_redacted_prompt_and_environment_model() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let secret = "sk-ant-abcdefghijklmnopqrstuvwxyz123456";
    let session_file = pi_session_file(
        repo,
        "pi-exact.jsonl",
        "pi-exact",
        &[("u1", now_ms() - 10_000, &format!("use {secret} and keep this"))],
    );
    let file = session_file.to_string_lossy().into_owned();
    stage_file(repo, "pi.txt", "pi\n");
    let committed = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-exact"),
            ("PI_SESSION_FILE", &file),
            ("PI_PROVIDER", "anthropic"),
            ("PI_MODEL", "claude-x"),
            ("PI_REASONING_LEVEL", "high"),
        ],
        "pi exact change",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    let prompts = prompt_note(repo, &commit).expect("Pi prompt note");
    assert!(prompts.contains("[redacted]"), "{prompts}");
    assert!(prompts.contains("keep this"), "{prompts}");
    assert!(!prompts.contains(secret), "secret leaked: {prompts}");
    assert!(prompts.contains("\"session_id\":\"pi-exact\""), "{prompts}");
    assert!(prompts.contains("\"message_id\":\"pi:pi-exact:u1\""), "{prompts}");
    let authors = author_note(repo, &commit).expect("Pi author note");
    assert_eq!(model_text(&authors), vec!["anthropic/claude-x".to_owned()]);
    assert!(authors.contains("\"harness\":\"pi\""), "{authors}");
    assert!(authors.contains("\"variant\":\"high\""), "{authors}");
    assert!(authors.contains("\"session_id\":\"pi-exact\""), "{authors}");
}

// Ephemeral Pi sessions capture model authorship without inventing prompts;
// mismatched session ids or cwds are rejected conservatively; active tree
// branches exclude abandoned prompts and file-recorded models work as fallback.
#[test]
fn pi_session_validation_ephemeral_and_branch_isolation() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);

    stage_file(repo, "ephemeral.txt", "ephemeral\n");
    let ephemeral = commit_env(
        repo,
        &[("PI_SESSION_ID", "pi-ephemeral"), ("PI_PROVIDER", "openai"), ("PI_MODEL", "ephemeral-model")],
        "ephemeral pi",
    );
    assert!(ephemeral.status.success(), "{}", output_text(&ephemeral));
    let ephemeral_commit = head(repo);
    assert_eq!(
        model_text(&author_note(repo, &ephemeral_commit).expect("ephemeral author")),
        vec!["openai/ephemeral-model".to_owned()]
    );
    assert!(prompt_note(repo, &ephemeral_commit).is_none(), "ephemeral Pi must not invent prompts");

    let mismatch_path = repo.join("mismatch.jsonl");
    write_pi_session(repo, &mismatch_path, "pi-other", &[("u1", now_ms() - 10_000, "wrong session prompt")]);
    stage_file(repo, "mismatch.txt", "mismatch\n");
    let mismatched = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-mismatch"),
            ("PI_SESSION_FILE", mismatch_path.to_string_lossy().as_ref()),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "mismatch-model"),
        ],
        "mismatched id",
    );
    assert!(mismatched.status.success(), "identified session id must not be blocked: {}", output_text(&mismatched));
    let mismatch_commit = head(repo);
    assert!(author_note(repo, &mismatch_commit).is_none(), "mismatched Pi file must not attribute");
    assert!(prompt_note(repo, &mismatch_commit).is_none());

    let outside = tempfile::tempdir().expect("outside cwd");
    let outside_file = repo.join("outside.jsonl");
    write_pi_session(outside.path(), &outside_file, "pi-outside", &[("u1", now_ms() - 10_000, "outside prompt")]);
    stage_file(repo, "outside.txt", "outside\n");
    let outside_commit = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-outside"),
            ("PI_SESSION_FILE", outside_file.to_string_lossy().as_ref()),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "outside-model"),
        ],
        "mismatched cwd",
    );
    assert!(outside_commit.status.success(), "{}", output_text(&outside_commit));
    let outside_head = head(repo);
    assert!(author_note(repo, &outside_head).is_none(), "wrong cwd must not attribute");
    assert!(prompt_note(repo, &outside_head).is_none());

    let tree_file = repo.join("tree.jsonl");
    let header = json!({
        "type": "session",
        "version": 3,
        "id": "pi-tree",
        "timestamp": "2027-01-01T00:00:00.000Z",
        "cwd": repo.to_string_lossy(),
    });
    let abandoned = json!({
        "type": "message",
        "id": "u_old",
        "parentId": null,
        "timestamp": "2027-01-01T00:00:00.000Z",
        "message": {"role": "user", "content": "abandoned prompt", "timestamp": now_ms() - 10_000}
    });
    let active = json!({
        "type": "message",
        "id": "u_new",
        "parentId": null,
        "timestamp": "2027-01-01T00:00:00.000Z",
        "message": {"role": "user", "content": [{"type": "text", "text": "active prompt"}], "timestamp": now_ms() - 9_000}
    });
    let assistant = json!({
        "type": "message",
        "id": "a_new",
        "parentId": "u_new",
        "timestamp": "2027-01-01T00:00:00.000Z",
        "message": {
            "role": "assistant",
            "provider": "file-provider",
            "model": "file-model",
            "thinkingLevel": "medium",
            "content": [],
            "timestamp": now_ms() - 8_000
        }
    });
    fs::write(&tree_file, format!("{header}\n{abandoned}\n{active}\n{assistant}\n")).expect("write tree fixture");
    stage_file(repo, "tree.txt", "tree\n");
    let tree_commit = commit_env(
        repo,
        &[("PI_SESSION_ID", "pi-tree"), ("PI_SESSION_FILE", tree_file.to_string_lossy().as_ref())],
        "tree branch",
    );
    assert!(tree_commit.status.success(), "{}", output_text(&tree_commit));
    let tree_head = head(repo);
    let tree_prompts = prompt_note(repo, &tree_head).expect("active branch prompt note");
    assert!(tree_prompts.contains("active prompt"), "{tree_prompts}");
    assert!(!tree_prompts.contains("abandoned prompt"), "{tree_prompts}");
    assert_eq!(
        model_text(&author_note(repo, &tree_head).expect("file model fallback")),
        vec!["file-provider/file-model".to_owned()]
    );
}

// Release bump commits are excluded from authorship capture while prompt
// capture remains governed only by the prompt setting.
#[test]
fn pi_release_bump_is_excluded_from_authorship() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let session_file =
        pi_session_file(repo, "release.jsonl", "pi-release", &[("u1", now_ms() - 10_000, "bump prompt")]);
    stage_file(repo, "package.json", "{}\n");
    let committed = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-release"),
            ("PI_SESSION_FILE", session_file.to_string_lossy().as_ref()),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "gpt-5.6-sol"),
        ],
        "build: bump version to 1.2.3",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    assert!(author_note(repo, &commit).is_none(), "release bump must not get authorship notes");
    assert!(prompt_note(repo, &commit).is_some(), "prompt capture is independent of authorship exclusions");
}
