use super::*;

#[test]
fn publish_records_prompt_notes_without_pushing_them() {
    let (directory, remote) = crate::support::repository_with_remote("origin");
    let repo = directory.path();
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch"],
    );
    let commit = commit_at_time(
        repo,
        "feature.txt",
        "feature\n",
        "feature change",
        BASE_TIME,
    );
    let short = commit.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt(
        "ses_root",
        "msg_p1",
        1,
        BASE_TIME * 1000 - 5_000,
        "publish prompt",
    );
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'feature change'",
        0,
        &format!("[feature/x {short}] feature change"),
    );
    let home = db.close();

    flow_ok(repo, home.path(), &["feature", "publish", "x"]);
    let stored = prompt_note(repo, &commit).expect("publish must record prompt notes");
    assert!(stored.contains("publish prompt"));
    let remote_prompts = String::from_utf8_lossy(
        &git_ok(remote.path(), &["for-each-ref", "refs/notes/prompts"]).stdout,
    )
    .trim()
    .to_owned();
    assert_eq!(remote_prompts, "", "prompt notes must not be pushed");
}

// gitflow.prompts.enabled=false turns off prompt capture at every boundary
// (publish and finish as well as recall).
#[test]
fn disabled_prompt_config_blocks_publish_and_finish_recording() {
    let (directory, remote) = crate::support::repository_with_remote("origin");
    let repo = directory.path();
    git_ok(repo, &["config", "gitflow.prompts.enabled", "false"]);
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch"],
    );
    let commit = commit_at_time(repo, "a.txt", "a\n", "change", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt(
        "ses_root",
        "msg_p1",
        1,
        BASE_TIME * 1000 - 5_000,
        "disabled prompt",
    );
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m change",
        0,
        &format!("[feature/x {short}] change"),
    );
    let home = db.close();

    flow_ok(repo, home.path(), &["feature", "publish", "x"]);
    assert!(prompt_note(repo, &commit).is_none());

    flow_ok(
        repo,
        home.path(),
        &["feature", "finish", "x", "--squash", "--no-fetch"],
    );
    assert!(prompt_note(repo, &head(repo)).is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/prompts"));

    let remote_prompts = String::from_utf8_lossy(
        &git_ok(remote.path(), &["for-each-ref", "refs/notes/prompts"]).stdout,
    )
    .trim()
    .to_owned();
    assert_eq!(remote_prompts, "");
}

// Squash finish unions the topic commits' prompt records onto the new squash
// commit on develop, so local recall keeps them after the topic branch is gone.
#[test]
fn squash_finish_consolidates_topic_prompts_onto_the_squash_commit() {
    let (directory, remote) = crate::support::repository_with_remote("origin");
    let repo = directory.path();
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch"],
    );
    let first = commit_at_time(repo, "a.txt", "a\n", "first change", BASE_TIME);
    let second = commit_at_time(repo, "b.txt", "b\n", "second change", BASE_TIME + 10);
    let first_short = first.chars().take(7).collect::<String>();
    let second_short = second.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt(
        "ses_root",
        "msg_p1",
        1,
        BASE_TIME * 1000 - 5_000,
        "first topic prompt",
    );
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'first change'",
        0,
        &format!("[feature/x {first_short}] first change"),
    );
    db.prompt(
        "ses_root",
        "msg_p2",
        2,
        (BASE_TIME + 5) * 1000,
        "second topic prompt",
    );
    db.shell(
        "ses_root",
        "msg_call2",
        (BASE_TIME + 10) * 1000 - 1_000,
        (BASE_TIME + 10) * 1000 + 1_000,
        "git commit -m 'second change'",
        0,
        &format!("[feature/x {second_short}] second change"),
    );
    let home = db.close();

    flow_ok(
        repo,
        home.path(),
        &["feature", "finish", "x", "--squash", "--no-fetch"],
    );
    assert!(!crate::support::branch_exists(repo, "feature/x"));
    let squash_commit = head(repo);
    let stored = prompt_note(repo, &squash_commit).expect("squash commit prompt note");
    assert!(stored.contains("first topic prompt"));
    assert!(stored.contains("second topic prompt"));
    let remote_prompts = String::from_utf8_lossy(
        &git_ok(remote.path(), &["for-each-ref", "refs/notes/prompts"]).stdout,
    )
    .trim()
    .to_owned();
    assert_eq!(remote_prompts, "", "prompt notes must not be pushed");

    let result = json_output(&flow_ok(
        repo,
        home.path(),
        &[
            "recall",
            "--prompts",
            "--commit",
            &squash_commit,
            "--format",
            "json",
            "--max-bytes",
            "0",
        ],
    ));
    assert_eq!(
        result["commits"][0]["prompts"],
        json!(["first topic prompt", "second topic prompt"])
    );
}

// Rebase updates rewrite commit SHAs; prompt notes follow the rewritten
// commits by patch id.
#[test]
fn update_rebase_maps_prompt_notes_to_rewritten_commits() {
    let directory = crate::integrate_support::setup();
    let repo = directory.path();
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch"],
    );
    let original = commit_at_time(repo, "a.txt", "a\n", "topic change", BASE_TIME);
    let short = original.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt(
        "ses_root",
        "msg_p1",
        1,
        BASE_TIME * 1000 - 5_000,
        "topic prompt",
    );
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'topic change'",
        0,
        &format!("[feature/x {short}] topic change"),
    );
    let home = db.close();

    git_ok(repo, &["checkout", "develop"]);
    commit_at_time(
        repo,
        "develop.txt",
        "develop\n",
        "advance develop",
        BASE_TIME + 30,
    );
    git_ok(repo, &["checkout", "feature/x"]);

    flow_ok(repo, home.path(), &["feature", "update", "x", "--rebase"]);
    let rebased = head(repo);
    assert_ne!(rebased, original);
    let stored = prompt_note(repo, &rebased).expect("rebased commit has prompt note");
    assert!(stored.contains("topic prompt"));
}

// A rebase update interrupted by a conflict keeps the captured prompt commit
// list in its resume state, and the resolved commit still receives the prompts
// even though conflict resolution changed the commit's patch id.
#[test]
fn update_rebase_keeps_prompts_across_conflict_resume() {
    let directory = crate::integrate_support::setup();
    let repo = directory.path();
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch"],
    );
    let original = commit_at_time(
        repo,
        "conflict.txt",
        "feature\n",
        "conflict change",
        BASE_TIME,
    );
    let short = original.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt(
        "ses_root",
        "msg_p1",
        1,
        BASE_TIME * 1000 - 5_000,
        "conflict prompt",
    );
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'conflict change'",
        0,
        &format!("[feature/x {short}] conflict change"),
    );
    let home = db.close();

    git_ok(repo, &["checkout", "develop"]);
    commit_at_time(
        repo,
        "conflict.txt",
        "develop\n",
        "conflict on develop",
        BASE_TIME + 30,
    );
    git_ok(repo, &["checkout", "feature/x"]);

    let conflicted = flow(repo, home.path(), &["feature", "update", "x", "--rebase"]);
    assert!(
        !conflicted.status.success(),
        "update must stop on a conflict: {}",
        output_text(&conflicted)
    );
    std::fs::write(repo.join("conflict.txt"), "resolved\n").expect("resolve conflict");
    git_ok(repo, &["add", "conflict.txt"]);

    flow_ok(repo, home.path(), &["feature", "update", "--continue", "x"]);
    let rebased = head(repo);
    assert_ne!(rebased, original);
    let stored = prompt_note(repo, &rebased).expect("resolved rebased commit has prompt note");
    assert!(stored.contains("conflict prompt"));
}

// Rebase finish rewrites the topic commits onto the parent; each prompt note
// follows its rewritten commit.
#[test]
fn rebase_finish_maps_prompt_notes_to_rewritten_commits() {
    let directory = crate::integrate_support::setup();
    let repo = directory.path();
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch"],
    );
    let original = commit_at_time(repo, "a.txt", "a\n", "topic change", BASE_TIME);
    let short = original.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt(
        "ses_root",
        "msg_p1",
        1,
        BASE_TIME * 1000 - 5_000,
        "topic prompt",
    );
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'topic change'",
        0,
        &format!("[feature/x {short}] topic change"),
    );
    let home = db.close();

    git_ok(repo, &["checkout", "develop"]);
    commit_at_time(
        repo,
        "develop.txt",
        "develop\n",
        "advance develop",
        BASE_TIME + 30,
    );
    git_ok(repo, &["checkout", "feature/x"]);

    flow_ok(repo, home.path(), &["feature", "finish", "x", "--rebase"]);
    let log_output = git_ok(
        repo,
        &["log", "--format=%H", "--grep=topic change", "develop"],
    );
    let log = String::from_utf8_lossy(&log_output.stdout);
    let rebased = log.lines().next().expect("rebased commit").to_owned();
    assert_ne!(rebased, original);
    let stored = prompt_note(repo, &rebased).expect("rebased commit has prompt note");
    assert!(stored.contains("topic prompt"));
}

// Prompt blocks participate in the --max-bytes budget: when only part of a
// record's prompts fit, the output stays within budget, reports truncation,
// and counts the omitted prompt blocks.
