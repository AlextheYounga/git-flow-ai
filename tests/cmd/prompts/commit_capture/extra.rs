use super::*;

// Registration infers Pi's exact PI_SESSION_ID, so a Pi participant can
// register without repeating --session and its later commits resolve through
// the registration fallback when no passive model is available.
#[test]
fn registration_infers_pi_session_environment() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let registered = command_with_env(
        env!("CARGO_BIN_EXE_git-flow"),
        repo,
        &[
            "agents",
            "register",
            "--name",
            "Pi agent",
            "--task",
            "Pi registration",
            "--model",
            "openai/registered-model",
        ],
        &[("PI_SESSION_ID", "pi-registered")],
    );
    assert!(registered.status.success(), "register failed: {}", output_text(&registered));
    let registered_text = output_text(&registered);
    assert!(registered_text.contains("Session: pi-registered"), "{registered_text}");
    stage_file(repo, "registered.txt", "registered\n");
    let committed = commit_env(repo, &[("PI_SESSION_ID", "pi-registered")], "registered pi commit");
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    let authors = author_note(repo, &commit).expect("registration fallback authorship");
    assert_eq!(model_text(&authors), vec!["openai/registered-model".to_owned()]);
    assert!(authors.contains("\"session_id\":\"pi-registered\""), "{authors}");
    assert!(prompt_note(repo, &commit).is_none(), "no passive prompt file means no prompts");
}

// The production handlers compose with preserved existing hooks through the
// prepare-commit-msg stage while still binding the correct post-commit note.
#[test]
fn prepare_stage_composes_with_existing_hook_chain() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    let hooks = repo.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("hooks dir");
    let binary = shell_quote(env!("CARGO_BIN_EXE_git-flow"));
    let marker = shell_quote(repo.join("hook-markers.txt").to_string_lossy().as_ref());
    write_executable(
        &hooks.join("pre-commit"),
        &format!("#!/bin/sh\nprintf 'pre\\n' >> {marker}\nexec {binary} provenance pre-commit\n"),
    );
    write_executable(
        &hooks.join("prepare-commit-msg"),
        &format!("#!/bin/sh\nprintf 'prepare\\n' >> {marker}\nexec {binary} provenance prepare-commit-msg \"$@\"\n"),
    );
    write_executable(
        &hooks.join("post-commit"),
        &format!("#!/bin/sh\nprintf 'post\\n' >> {marker}\nexec {binary} provenance post-commit\n"),
    );
    let session_file = pi_session_file(repo, "chain.jsonl", "pi-chain", &[("u1", now_ms() - 10_000, "chain prompt")]);
    stage_file(repo, "chain.txt", "chain\n");
    let committed = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-chain"),
            ("PI_SESSION_FILE", session_file.to_string_lossy().as_ref()),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "chain-model"),
        ],
        "chain commit",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    let markers = fs::read_to_string(repo.join("hook-markers.txt")).expect("marker file");
    assert_eq!(markers, "pre\nprepare\npost\n");
    let commit = head(repo);
    assert!(prompt_note(repo, &commit).expect("chain prompt note").contains("chain prompt"));
    assert_eq!(
        model_text(&author_note(repo, &commit).expect("chain author note")),
        vec!["openai/chain-model".to_owned()]
    );
}

// --no-verify bypasses pre-commit enforcement as Git's documented limit, and
// re-running post-commit with another strong session never overwrites the
// commit's already stored provenance.
#[test]
fn no_verify_bypasses_enforcement_and_existing_strong_match_is_preserved() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    stage_file(repo, "bypass.txt", "bypass\n");
    let bypassed =
        command_with_env("git", repo, &["commit", "-q", "--no-verify", "-m", "bypass"], &[("CLAUDECODE", "1")]);
    assert!(bypassed.status.success(), "--no-verify must bypass enforcement: {}", output_text(&bypassed));
    assert!(author_note(repo, &head(repo)).is_none());

    let first = pi_session_file(repo, "first.jsonl", "pi-strong", &[("u1", now_ms() - 10_000, "strong prompt")]);
    let first_file = first.to_string_lossy().into_owned();
    let first_envs = [
        ("PI_SESSION_ID", "pi-strong"),
        ("PI_SESSION_FILE", first_file.as_str()),
        ("PI_PROVIDER", "openai"),
        ("PI_MODEL", "strong-model"),
    ];
    stage_file(repo, "strong.txt", "strong\n");
    let committed = commit_env(repo, &first_envs, "strong commit");
    assert!(committed.status.success(), "{}", output_text(&committed));
    let commit = head(repo);
    let original_prompt = prompt_note(repo, &commit).expect("original prompt note");
    let original_author = author_note(repo, &commit).expect("original author note");

    let second = pi_session_file(repo, "second.jsonl", "pi-other", &[("u1", now_ms() - 10_000, "other prompt")]);
    let second_file = second.to_string_lossy().into_owned();
    let rerun = command_with_env(
        env!("CARGO_BIN_EXE_git-flow"),
        repo,
        &["provenance", "post-commit"],
        &[
            ("PI_SESSION_ID", "pi-other"),
            ("PI_SESSION_FILE", &second_file),
            ("PI_PROVIDER", "anthropic"),
            ("PI_MODEL", "other-model"),
        ],
    );
    assert!(rerun.status.success(), "post-commit entrypoint failed: {}", output_text(&rerun));
    assert_eq!(prompt_note(repo, &commit).expect("prompt note remains"), original_prompt);
    assert_eq!(author_note(repo, &commit).expect("author note remains"), original_author);
}

// Skipping authorship must not disable the separate identity policy or prompt
// recording. Otherwise an authorship-only escape hatch could bypass a required
// registration or silently discard enabled prompt provenance.
#[test]
fn authorship_skip_does_not_disable_enforcement_or_prompt_capture() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    stage_file(repo, "change.txt", "change\n");

    let blocked = commit_env(repo, &[("CLAUDECODE", "1"), ("GITFLOW_AUTHORSHIP_SKIP", "1")], "unidentified");
    assert!(!blocked.status.success(), "authorship skip must not bypass enforcement: {}", output_text(&blocked));

    let session_file =
        pi_session_file(repo, "skip.jsonl", "pi-skip", &[("u1", now_ms() - 10_000, "prompt despite authorship skip")]);
    let file = session_file.to_string_lossy().into_owned();
    let committed = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-skip"),
            ("PI_SESSION_FILE", &file),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "test-model"),
            ("GITFLOW_AUTHORSHIP_SKIP", "1"),
        ],
        "prompt without authorship",
    );
    assert!(committed.status.success(), "identified commit failed: {}", output_text(&committed));
    let commit = head(repo);
    assert!(author_note(repo, &commit).is_none(), "authorship skip must prevent model attribution");
    assert!(
        prompt_note(repo, &commit).expect("prompt remains enabled").contains("prompt despite authorship skip"),
        "authorship skip must not discard enabled prompt capture"
    );
}
