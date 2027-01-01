use super::*;
use std::{sync::Barrier, thread};

// Default enforcement blocks a positively identified agent harness with no
// identified session, gives an exact-session registration/retry route, and
// allows the retried commit once that session is registered. The warn policy
// allows the same unidentified commit with a warning but does not change the
// prompt/authorship settings of identified sessions.
#[test]
fn enforcement_blocks_unidentified_agent_and_warn_allows_without_changing_capture() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    stage_file(repo, "blocked.txt", "blocked\n");
    let had_head = git_at(repo, &["rev-parse", "--verify", "HEAD"], &[]).status.success();
    let blocked = commit_env(repo, &[("CLAUDECODE", "1")], "blocked change");
    assert!(!blocked.status.success(), "unidentified agent commit must be blocked");
    let text = output_text(&blocked);
    assert!(text.contains("blocked commit from Claude Code"), "{text}");
    assert!(text.contains("agents register"), "{text}");
    assert!(text.contains("--session"), "{text}");
    assert!(text.contains("GIT_FLOW_SESSION_ID"), "{text}");
    assert_eq!(
        git_at(repo, &["rev-parse", "--verify", "HEAD"], &[]).status.success(),
        had_head,
        "blocked commit must not create a commit"
    );

    let unregistered =
        commit_env(repo, &[("CLAUDECODE", "1"), ("GIT_FLOW_SESSION_ID", "claude-session-1")], "unregistered session");
    assert!(
        !unregistered.status.success(),
        "an arbitrary session token must not bypass registration: {}",
        output_text(&unregistered)
    );

    register_agent(repo, "claude-session-1", "openai/gpt-5.6-sol");
    let retried =
        commit_env(repo, &[("CLAUDECODE", "1"), ("GIT_FLOW_SESSION_ID", "claude-session-1")], "blocked change");
    assert!(retried.status.success(), "registered retry failed: {}", output_text(&retried));
    let commit = head(repo);
    let authors = author_note(repo, &commit).expect("registered authorship note");
    assert_eq!(model_text(&authors), vec!["openai/gpt-5.6-sol".to_owned()]);
    assert!(authors.contains(&format!("\"message_id\":\"git-flow:agent:{commit}\"")), "{authors}");

    git_ok(repo, &["config", "gitflow.agents.enforcement", "warn"]);
    stage_file(repo, "warned.txt", "warned\n");
    let warned = commit_env(repo, &[("CLAUDECODE", "1")], "warn change");
    assert!(warned.status.success(), "warn policy must allow commit: {}", output_text(&warned));
    let warned_text = output_text(&warned);
    assert!(warned_text.contains("warning:"), "{warned_text}");
    assert!(warned_text.contains("gitflow.agents.enforcement=warn"), "{warned_text}");
    assert!(author_note(repo, &head(repo)).is_none(), "unidentified session stays unattributed");

    let session_file = pi_session_file(repo, "session.jsonl", "pi-warn", &[("u1", now_ms() - 10_000, "warn prompt")]);
    let file = session_file.to_string_lossy().into_owned();
    stage_file(repo, "pi-warn.txt", "pi warn\n");
    let captured = commit_env(
        repo,
        &[
            ("CLAUDECODE", "1"),
            ("PI_SESSION_ID", "pi-warn"),
            ("PI_SESSION_FILE", &file),
            ("PI_PROVIDER", "anthropic"),
            ("PI_MODEL", "claude-4"),
            ("PI_REASONING_LEVEL", "high"),
        ],
        "warn captured change",
    );
    assert!(captured.status.success(), "{}", output_text(&captured));
    let captured_commit = head(repo);
    assert_eq!(
        model_text(&author_note(repo, &captured_commit).expect("warn authorship")),
        vec!["anthropic/claude-4".to_owned()]
    );
    assert!(prompt_note(repo, &captured_commit).expect("warn prompt note").contains("warn prompt"));
}

// Enforcement precedence follows effective Git config (local over global) and
// falls back to the shared .gitflow file only when Git config is unset.
#[test]
fn enforcement_precedence_uses_git_and_shared_config() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit"]);
    let global = temp_dir();
    let global_file = global.path().join("gitconfig");
    fs::write(&global_file, "[gitflow \"agents\"]\n\tenforcement = warn\n").expect("write global config");
    let global_arg = global_file.to_string_lossy().into_owned();
    let shared = repo.join(".gitflow");
    fs::write(&shared, "[gitflow \"agents\"]\n\tenforcement = block\n").expect("write shared config");

    stage_file(repo, "global-warn.txt", "global warn\n");
    let allowed = commit_env(repo, &[("CLAUDECODE", "1"), ("GIT_CONFIG_GLOBAL", &global_arg)], "global warn");
    assert!(allowed.status.success(), "global warn should allow: {}", output_text(&allowed));

    let before = head(repo);
    git_ok(repo, &["config", "gitflow.agents.enforcement", "block"]);
    stage_file(repo, "local-block.txt", "local block\n");
    let blocked = commit_env(repo, &[("CLAUDECODE", "1"), ("GIT_CONFIG_GLOBAL", &global_arg)], "local block");
    assert!(!blocked.status.success(), "local block must override global warn");
    assert_eq!(head(repo), before, "failure must not create a commit");
    git_ok(repo, &["config", "--unset", "gitflow.agents.enforcement"]);

    fs::write(&shared, "[gitflow \"agents\"]\n\tenforcement = warn\n").expect("rewrite shared warn");
    let shared_allowed = commit_env(repo, &[("CLAUDECODE", "1"), ("GIT_CONFIG_GLOBAL", null_device())], "shared warn");
    assert!(shared_allowed.status.success(), "shared warn should allow: {}", output_text(&shared_allowed));
}

// Humans, unknown callers, CI, bare session env, and generic inherited harness
// markers are not conclusive agent identity and are never blocked by default.
#[test]
fn humans_unknown_and_generic_markers_are_not_blocked() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    for (index, envs) in [
        vec![],
        vec![("CI", "1")],
        vec![("OPENCODE", "1")],
        vec![("PI_CODING_AGENT", "true"), ("AI_AGENT", "pi")],
        vec![("CODEX_HOME", "/tmp/codex-config")],
        vec![("GIT_FLOW_SESSION_ID", "unmatched-session")],
    ]
    .into_iter()
    .enumerate()
    {
        stage_file(repo, &format!("human-{index}.txt"), "human change\n");
        let committed = commit_env(repo, &envs, &format!("human change {index}"));
        assert!(committed.status.success(), "caller {envs:?} must not block: {}", output_text(&committed));
        let commit = head(repo);
        assert!(author_note(repo, &commit).is_none(), "caller {envs:?} must not get authorship");
        assert!(prompt_note(repo, &commit).is_none(), "caller {envs:?} must not get prompts");
    }
}

// An aborted commit leaves no captured context behind: later commits from
// another exact session or a human receive only their own live context, never
// the aborted attempt's prompts. --no-verify bypasses pre-commit enforcement,
// but post-commit still resolves the current session's context.
#[test]
fn aborted_session_context_is_not_attached_to_later_commits() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let hooks = repo.join(".git/hooks");
    write_executable(&hooks.join("commit-msg"), "#!/bin/sh\nexit 1\n");
    let stale_file = pi_session_file(repo, "stale.jsonl", "pi-abort", &[("u1", now_ms() - 10_000, "stale prompt")]);
    let stale_file = stale_file.to_string_lossy().into_owned();
    let stale_envs = [
        ("PI_SESSION_ID", "pi-abort"),
        ("PI_SESSION_FILE", stale_file.as_str()),
        ("PI_PROVIDER", "openai"),
        ("PI_MODEL", "stale-model"),
    ];
    stage_file(repo, "stale.txt", "stale\n");
    let before = git_at(repo, &["rev-parse", "--verify", "HEAD"], &[]).status.success();
    let aborted = commit_env(repo, &stale_envs, "aborted change");
    assert!(!aborted.status.success(), "failing commit-msg should abort the commit");
    assert_eq!(
        git_at(repo, &["rev-parse", "--verify", "HEAD"], &[]).status.success(),
        before,
        "aborted commit must not create a commit"
    );

    fs::remove_file(hooks.join("commit-msg")).expect("remove failing hook");
    let fresh_file = pi_session_file(repo, "fresh.jsonl", "pi-fresh", &[("u1", now_ms() - 10_000, "fresh prompt")]);
    let fresh_file = fresh_file.to_string_lossy().into_owned();
    let fresh_envs = [
        ("PI_SESSION_ID", "pi-fresh"),
        ("PI_SESSION_FILE", fresh_file.as_str()),
        ("PI_PROVIDER", "anthropic"),
        ("PI_MODEL", "fresh-model"),
    ];
    let bypassed = command_with_env("git", repo, &["commit", "-q", "--no-verify", "-m", "fresh change"], &fresh_envs);
    assert!(bypassed.status.success(), "--no-verify commit failed: {}", output_text(&bypassed));
    let bypass_commit = head(repo);
    let prompts = prompt_note(repo, &bypass_commit).expect("current session prompts captured live");
    assert!(prompts.contains("fresh prompt") && !prompts.contains("stale prompt"), "{prompts}");
    assert_eq!(
        model_text(&author_note(repo, &bypass_commit).expect("current session author")),
        vec!["anthropic/fresh-model".to_owned()]
    );

    stage_file(repo, "human.txt", "human\n");
    let human = command_with_env("git", repo, &["commit", "-q", "--no-verify", "-m", "human change"], &[]);
    assert!(human.status.success(), "human commit failed: {}", output_text(&human));
    let human_commit = head(repo);
    assert!(prompt_note(repo, &human_commit).is_none(), "human commit received stale prompts");
    assert!(author_note(repo, &human_commit).is_none(), "human commit received stale authorship");

    let revert = command_with_env("git", repo, &["revert", "--no-edit", "HEAD"], &[]);
    assert!(revert.status.success(), "revert failed: {}", output_text(&revert));
    assert!(prompt_note(repo, &head(repo)).is_none(), "revert commit received stale prompts");
}

// --amend gets its own captured prompt/model for the replacement commit
// while the earlier commit's stored provenance records remain unchanged.
#[test]
fn amend_captures_own_context_and_preserves_original_notes() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let first_file = pi_session_file(repo, "first.jsonl", "pi-first", &[("u1", now_ms() - 10_000, "first prompt")]);
    let first_file_text = first_file.to_string_lossy().into_owned();
    let envs = [
        ("PI_SESSION_ID", "pi-first"),
        ("PI_SESSION_FILE", first_file_text.as_str()),
        ("PI_PROVIDER", "openai"),
        ("PI_MODEL", "first-model"),
    ];
    stage_file(repo, "amend.txt", "first\n");
    let first = commit_env(repo, &envs, "first message");
    assert!(first.status.success(), "{}", output_text(&first));
    let original = head(repo);
    assert!(prompt_note(repo, &original).expect("original prompts").contains("first prompt"));

    let second_file = pi_session_file(repo, "second.jsonl", "pi-second", &[("u1", now_ms() - 10_000, "second prompt")]);
    let second_file_text = second_file.to_string_lossy().into_owned();
    let second_envs = [
        ("PI_SESSION_ID", "pi-second"),
        ("PI_SESSION_FILE", second_file_text.as_str()),
        ("PI_PROVIDER", "anthropic"),
        ("PI_MODEL", "second-model"),
    ];
    stage_file(repo, "amend.txt", "second\n");
    let amended = command_with_env("git", repo, &["commit", "--amend", "-q", "-m", "amended message"], &second_envs);
    assert!(amended.status.success(), "{}", output_text(&amended));
    let replacement = head(repo);
    assert_ne!(replacement, original);
    let original_parents = git_ok(repo, &["show", "-s", "--format=%P", &original]).stdout;
    let replacement_parents = git_ok(repo, &["show", "-s", "--format=%P", &replacement]).stdout;
    assert_eq!(replacement_parents, original_parents, "amend must replace, not follow, the original commit");
    let prompts = prompt_note(repo, &replacement).expect("amended prompt note");
    assert!(prompts.contains("second prompt"), "{prompts}");
    assert!(!prompts.contains("first prompt"), "{prompts}");
    let authors = author_note(repo, &replacement).expect("amended authorship note");
    assert_eq!(model_text(&authors), vec!["anthropic/second-model".to_owned()]);
    assert!(prompt_note(repo, &original).expect("original prompt note preserved").contains("first prompt"));
    assert_eq!(
        model_text(&author_note(repo, &original).expect("original author preserved")),
        vec!["openai/first-model".to_owned()]
    );
}

// Disabling prompt recording prevents new prompt material without disabling
// authorship; mode none disables authorship without disabling prompts; coauthor
// adds a public trailer without private notes.
#[test]
fn prompt_and_authorship_settings_are_independent() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "commit-msg", "post-commit"]);
    let session_file =
        pi_session_file(repo, "session.jsonl", "pi-settings", &[("u1", now_ms() - 10_000, "setting prompt")]);
    let file = session_file.to_string_lossy().into_owned();
    let envs = [
        ("PI_SESSION_ID", "pi-settings"),
        ("PI_SESSION_FILE", file.as_str()),
        ("PI_PROVIDER", "openai"),
        ("PI_MODEL", "gpt-5.6-sol"),
    ];

    git_ok(repo, &["config", "gitflow.prompts.enabled", "false"]);
    stage_file(repo, "a.txt", "a\n");
    let first = commit_env(repo, &envs, "prompts disabled");
    assert!(first.status.success(), "{}", output_text(&first));
    let first_commit = head(repo);
    assert!(prompt_note(repo, &first_commit).is_none());
    assert_eq!(
        model_text(&author_note(repo, &first_commit).expect("authorship despite prompts disabled")),
        vec!["openai/gpt-5.6-sol".to_owned()]
    );

    git_ok(repo, &["config", "--unset", "gitflow.prompts.enabled"]);
    git_ok(repo, &["config", "gitflow.authorship.mode", "none"]);
    stage_file(repo, "b.txt", "b\n");
    let second = commit_env(repo, &envs, "authorship none");
    assert!(second.status.success(), "{}", output_text(&second));
    let second_commit = head(repo);
    assert!(author_note(repo, &second_commit).is_none());
    assert!(prompt_note(repo, &second_commit).expect("prompts still captured").contains("setting prompt"));

    git_ok(repo, &["config", "gitflow.authorship.mode", "coauthor"]);
    stage_file(repo, "c.txt", "c\n");
    let third = commit_env(repo, &envs, "coauthor change");
    assert!(third.status.success(), "{}", output_text(&third));
    let third_commit = head(repo);
    let message = String::from_utf8_lossy(&git_ok(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(message.contains("Co-authored-by: openai/gpt-5.6-sol"), "{message}");
    assert!(author_note(repo, &third_commit).is_none(), "coauthor mode must not write private notes");
    assert!(prompt_note(repo, &third_commit).is_some());
}

// Concurrent real commits from two linked worktrees and exact Pi sessions keep
// each live capture attached to its own commit and preserve both notes-ref updates.
#[test]
fn concurrent_worktree_commits_do_not_cross_attribute_or_lose_notes() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let worktree_a = repo.join("wt-a");
    let worktree_b = repo.join("wt-b");
    git_ok(repo, &["worktree", "add", "-q", "-b", "feature/a", worktree_a.to_str().expect("path")]);
    git_ok(repo, &["worktree", "add", "-q", "-b", "feature/b", worktree_b.to_str().expect("path")]);
    write_pi_session(&worktree_a, &worktree_a.join("session.jsonl"), "pi-a", &[("u1", now_ms() - 10_000, "prompt A")]);
    write_pi_session(&worktree_b, &worktree_b.join("session.jsonl"), "pi-b", &[("u1", now_ms() - 10_000, "prompt B")]);
    stage_file(&worktree_a, "a.txt", "a\n");
    stage_file(&worktree_b, "b.txt", "b\n");
    let barrier = Barrier::new(2);
    thread::scope(|scope| {
        let reference = &barrier;
        let first = scope.spawn(|| {
            let file = worktree_a.join("session.jsonl").to_string_lossy().into_owned();
            let envs = [
                ("PI_SESSION_ID", "pi-a"),
                ("PI_SESSION_FILE", file.as_str()),
                ("PI_PROVIDER", "openai"),
                ("PI_MODEL", "model-a"),
            ];
            reference.wait();
            let output = commit_env(&worktree_a, &envs, "commit A");
            assert!(output.status.success(), "commit A failed: {}", output_text(&output));
        });
        let second = scope.spawn(|| {
            let file = worktree_b.join("session.jsonl").to_string_lossy().into_owned();
            let envs = [
                ("PI_SESSION_ID", "pi-b"),
                ("PI_SESSION_FILE", file.as_str()),
                ("PI_PROVIDER", "openai"),
                ("PI_MODEL", "model-b"),
            ];
            reference.wait();
            let output = commit_env(&worktree_b, &envs, "commit B");
            assert!(output.status.success(), "commit B failed: {}", output_text(&output));
        });
        first.join().expect("join commit A");
        second.join().expect("join commit B");
    });
    let commit_a = String::from_utf8_lossy(&git_ok(&worktree_a, &["rev-parse", "HEAD"]).stdout).trim().to_owned();
    let commit_b = String::from_utf8_lossy(&git_ok(&worktree_b, &["rev-parse", "HEAD"]).stdout).trim().to_owned();
    assert_ne!(commit_a, commit_b);
    let prompts_a = prompt_note(repo, &commit_a).expect("prompt A note");
    let prompts_b = prompt_note(repo, &commit_b).expect("prompt B note");
    assert!(prompts_a.contains("prompt A") && !prompts_a.contains("prompt B"), "{prompts_a}");
    assert!(prompts_b.contains("prompt B") && !prompts_b.contains("prompt A"), "{prompts_b}");
    assert!(prompts_a.contains("\"message_id\":\"pi:pi-a:u1\""), "{prompts_a}");
    assert!(prompts_b.contains("\"message_id\":\"pi:pi-b:u1\""), "{prompts_b}");
    assert_eq!(model_text(&author_note(repo, &commit_a).expect("author A")), vec!["openai/model-a".to_owned()]);
    assert_eq!(model_text(&author_note(repo, &commit_b).expect("author B")), vec!["openai/model-b".to_owned()]);
}

// `git flow init` installs the unified pre-commit, commit-msg, post-commit,
// and pre-push hooks. Through those installed launchers a real commit enforces
// agent identity and attaches the exact session's prompt and model without any
// hidden command invocation.
#[test]
fn init_installed_hooks_enforce_and_capture_commit_provenance() {
    let directory = repository();
    let repo = directory.path();
    let data_home = temp_dir();
    flow_ok(repo, data_home.path(), &["init", "--defaults", "--no-skills"]);
    git_ok(repo, &["config", "gitflow.notes.enabled", "true"]);
    git_ok(repo, &["config", "gitflow.authorship.mode", "notes"]);
    let hooks = repo.join(".git/hooks");
    for hook in ["pre-commit", "commit-msg", "post-commit", "pre-push"] {
        assert!(hooks.join(hook).is_file(), "init must install {hook}");
        assert!(hooks.join(format!("{hook}.git-flow-executable")).is_file(), "init must record executable for {hook}");
    }
    assert!(!hooks.join("prepare-commit-msg").exists(), "init no longer installs prepare-commit-msg");

    stage_file(repo, "blocked.txt", "blocked\n");
    let before = git_at(repo, &["rev-parse", "--verify", "HEAD"], &[]).status.success();
    let blocked = commit_env(repo, &[("CLAUDECODE", "1")], "blocked by init hook");
    assert!(!blocked.status.success(), "init pre-commit hook must enforce agent identity: {}", output_text(&blocked));
    assert_eq!(
        git_at(repo, &["rev-parse", "--verify", "HEAD"], &[]).status.success(),
        before,
        "blocked commit must not create a commit"
    );

    let session_file =
        pi_session_file(repo, "init-session.jsonl", "pi-init", &[("u1", now_ms() - 10_000, "init prompt")]);
    let file = session_file.to_string_lossy().into_owned();
    let committed = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-init"),
            ("PI_SESSION_FILE", &file),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "init-model"),
        ],
        "init-captured change",
    );
    assert!(committed.status.success(), "identified commit failed: {}", output_text(&committed));
    let commit = head(repo);
    assert!(prompt_note(repo, &commit).expect("init hook prompt note").contains("init prompt"));
    assert_eq!(
        model_text(&author_note(repo, &commit).expect("init hook authorship note")),
        vec!["openai/init-model".to_owned()]
    );
}

// Provenance notes stay local: hooks write only local notes refs and never
// push or fetch anything.
#[test]
fn commit_provenance_notes_stay_local() {
    let directory = repository();
    let repo = directory.path();
    initialize_identity_config(repo);
    install_hooks(repo, &["pre-commit", "post-commit"]);
    let remote = tempfile::tempdir().expect("remote dir");
    git_ok(remote.path(), &["init", "--bare", "-q"]);
    git_ok(repo, &["remote", "add", "origin", remote.path().to_str().expect("remote path")]);
    let session_file = pi_session_file(repo, "session.jsonl", "pi-local", &[("u1", now_ms() - 10_000, "local prompt")]);
    let file = session_file.to_string_lossy().into_owned();
    stage_file(repo, "local.txt", "local\n");
    let committed = commit_env(
        repo,
        &[
            ("PI_SESSION_ID", "pi-local"),
            ("PI_SESSION_FILE", &file),
            ("PI_PROVIDER", "openai"),
            ("PI_MODEL", "gpt-5.6-sol"),
        ],
        "local only",
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    assert!(notes_ref_exists(repo, "refs/notes/prompts"));
    assert!(notes_ref_exists(repo, "refs/notes/authorship"));
    let remote_refs = git_at(remote.path(), &["for-each-ref", "--format=%(refname)"], &[]);
    assert_eq!(String::from_utf8_lossy(&remote_refs.stdout).trim(), "", "hooks must never publish notes");
}
