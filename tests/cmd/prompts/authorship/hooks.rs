use super::*;

// In the default notes mode the post-commit hook records the model reported by
// the participant registration whose session matches the caller, then falls
// back to `gitflow.authorship.model`; a stale registration sharing the
// worktree and identity does not override either. Plain recall never exposes
// the recorded model.
#[test]
fn commit_hook_records_registered_model_authorship_per_commit() {
    let directory = repository();
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["init", "--defaults"]);
    git_ok(repo, &["config", "extensions.worktreeConfig", "true"]);
    let data_home = temp_dir();
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");

    let mut commits = Vec::new();
    for (name, model, file) in [
        ("orders", "openrouter/deepseek/deepseek-v4.1-flash-1017", "orders.txt"),
        ("checkout", "openai/gpt-5.6-sol", "checkout.txt"),
    ] {
        flow_ok(repo, temp_dir().path(), &["feature", "start", name, "--worktree", "--no-note", "--no-fetch"]);
        let worktree = repo.join(format!(".worktrees/feature/{name}"));
        let email = format!("agent-{name}@example.org");
        git_ok(&worktree, &["config", "--worktree", "user.name", &format!("Agent {name}")]);
        git_ok(&worktree, &["config", "--worktree", "user.email", &email]);
        git_ok(&worktree, &["config", "--worktree", "gitflow.messages.identity", &email]);
        let session = if name == "orders" {
            flow_ok(
                &worktree,
                temp_dir().path(),
                &[
                    "agents",
                    "register",
                    "--name",
                    "Agent orders",
                    "--task",
                    "Shared feature",
                    "--model",
                    model,
                    "--session",
                    "ses-orders",
                ],
            );
            "ses-orders"
        } else {
            git_ok(&worktree, &["config", "--worktree", "gitflow.authorship.model", model]);
            flow_ok(
                &worktree,
                temp_dir().path(),
                &[
                    "agents",
                    "register",
                    "--name",
                    "Agent checkout",
                    "--task",
                    "Shared feature",
                    "--model",
                    "stale/old-model",
                    "--session",
                    "ses-stale",
                ],
            );
            "ses-unmatched"
        };
        fs::write(worktree.join(file), "change\n").expect("write commit file");
        git_ok(&worktree, &["add", file]);
        let message = format!("feat({name}): add {name}");
        let committed = git_at(
            &worktree,
            &["commit", "-m", &message],
            &[
                ("GIT_FLOW_SESSION_ID", session),
                ("OPENCODE_SESSION_ID", ""),
                ("CLAUDE_CODE_SESSION_ID", ""),
                ("XDG_DATA_HOME", data_home_path),
            ],
        );
        assert!(committed.status.success(), "git commit failed: {}", output_text(&committed));
        let commit = head(&worktree);
        let stored = authorship_note(repo, &commit).expect("post-commit hook must record authorship");
        assert!(stored.contains("\"model\":"), "stored note: {stored}");
        commits.push((commit, model.to_owned()));
    }

    for (commit, model) in &commits {
        let stored = authorship_note(repo, commit).expect("authorship note exists");
        assert!(stored.contains(&format!("\"model\":\"{}\"", model.split_once('/').unwrap().1)), "{stored}");
        assert!(!stored.contains("stale/old-model"), "stale registration must not attribute the commit: {stored}");
        let plain = json_output(&flow_ok(
            repo,
            temp_dir().path(),
            &["recall", "--commit", commit, "--format", "json", "--max-bytes", "0"],
        ));
        assert!(models(&plain["commits"][0]).is_empty(), "plain recall must not expose models: {plain}");
        let authored = json_output(&flow_ok(
            repo,
            temp_dir().path(),
            &["recall", "--authorship", "--commit", commit, "--format", "json", "--max-bytes", "0"],
        ));
        assert_eq!(models(&authored["commits"][0]), vec![model.clone()]);
    }
}

// A persistent report from an earlier caller in the same worktree with the same
// identity must not attribute a later caller's commit. Without a matching
// session or configured model, attribution stays unknown; configuring
// `gitflow.authorship.model` supplies an explicit fallback.
#[test]
fn stale_registration_does_not_attribute_another_callers_commit() {
    let directory = repository();
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["init", "--defaults"]);
    flow_ok(
        repo,
        temp_dir().path(),
        &[
            "agents",
            "register",
            "--name",
            "Earlier agent",
            "--task",
            "Earlier work",
            "--model",
            "old/model",
            "--session",
            "ses-old",
        ],
    );
    let data_home = temp_dir();
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    let envs = [
        ("GIT_FLOW_SESSION_ID", "ses-other"),
        ("OPENCODE_SESSION_ID", ""),
        ("CLAUDE_CODE_SESSION_ID", ""),
        ("XDG_DATA_HOME", data_home_path),
    ];

    fs::write(repo.join("first.txt"), "first\n").expect("write commit file");
    git_ok(repo, &["add", "first.txt"]);
    let first = git_at(repo, &["commit", "-m", "feat: first change"], &envs);
    assert!(first.status.success(), "git commit failed: {}", output_text(&first));
    let first_commit = head(repo);
    assert!(
        authorship_note(repo, &first_commit).is_none(),
        "mismatched registration must not attribute an unknown caller"
    );

    git_ok(repo, &["config", "gitflow.authorship.model", "configured/model"]);
    fs::write(repo.join("second.txt"), "second\n").expect("write commit file");
    git_ok(repo, &["add", "second.txt"]);
    let second = git_at(repo, &["commit", "-m", "feat: second change"], &envs);
    assert!(second.status.success(), "git commit failed: {}", output_text(&second));
    let second_commit = head(repo);
    let stored = authorship_note(repo, &second_commit).expect("configured model fallback should attribute");
    assert!(stored.contains("\"provider\":\"configured\""), "configured model note: {stored}");
    assert!(stored.contains("\"model\":\"model\""), "configured model note: {stored}");
    assert!(
        stored.contains(&format!("\"message_id\":\"git-flow:model:{second_commit}\"")),
        "configured fallback marker: {stored}"
    );
    assert!(!stored.contains("old"), "stale registration leaked into attribution: {stored}");
}

// In coauthor mode the commit-msg hook uses a session-matched registered model
// when OpenCode's database cannot identify the author, keeping attribution
// public in the commit trailer without creating private notes.
#[test]
fn coauthor_hook_uses_registered_model_without_opencode() {
    let directory = repository();
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["init", "--defaults"]);
    git_ok(repo, &["config", "gitflow.authorship.mode", "coauthor"]);
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--no-note", "--no-fetch"]);
    flow_ok(
        repo,
        temp_dir().path(),
        &[
            "agents",
            "register",
            "--name",
            "Model agent",
            "--task",
            "Coauthor attribution",
            "--model",
            "openrouter/deepseek/deepseek-v4.1-flash-1017",
            "--session",
            "ses-coauthor",
        ],
    );
    let data_home = temp_dir();
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    fs::write(repo.join("change.txt"), "change\n").expect("write commit file");
    git_ok(repo, &["add", "change.txt"]);
    let committed = git_at(
        repo,
        &["commit", "-m", "feat: add change"],
        &[
            ("GIT_FLOW_SESSION_ID", "ses-coauthor"),
            ("OPENCODE_SESSION_ID", ""),
            ("CLAUDE_CODE_SESSION_ID", ""),
            ("XDG_DATA_HOME", data_home_path),
        ],
    );
    assert!(committed.status.success(), "git commit failed: {}", output_text(&committed));
    let commit = head(repo);
    let message = String::from_utf8_lossy(&git_ok(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(
        message.contains("Co-authored-by: openrouter/deepseek/deepseek-v4.1-flash-1017"),
        "missing model trailer: {message}"
    );
    assert!(authorship_note(repo, &commit).is_none(), "coauthor mode must not write private notes");
    let authored = json_output(&flow_ok(
        repo,
        temp_dir().path(),
        &["recall", "--authorship", "--commit", &commit, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&authored["commits"][0]), vec!["openrouter/deepseek/deepseek-v4.1-flash-1017".to_owned()]);
}
