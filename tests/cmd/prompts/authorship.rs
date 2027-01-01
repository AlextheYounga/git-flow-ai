use super::*;
use crate::{integrate_support, support};
use std::time::{SystemTime, UNIX_EPOCH};

#[path = "authorship/coauthor.rs"]
mod coauthor;
#[path = "authorship/hooks.rs"]
mod hooks;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

fn authorship_note(directory: &Path, commit: &str) -> Option<String> {
    let output = git_at(directory, &["notes", "--ref=refs/notes/authorship", "show", commit], &[]);
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn models(record: &serde_json::Value) -> Vec<String> {
    record
        .get("models")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn add_assistant_for_shell(db: &PromptDb, session: &str, message_id: &str, provider: &str, model: &str) {
    db.assistant(session, message_id, provider, model, "medium", "build");
}

// Default authorship mode records private model notes at publish without
// pushing the local-only refinement ref, and plain recall includes those
// stored models by default just like --authorship.
#[test]
fn publish_records_private_model_notes_without_pushing_them() {
    let (directory, remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--note", "--no-fetch"]);
    let commit = commit_at_time(repo, "feature.txt", "feature\n", "feature change", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p1", 1, BASE_TIME * 1000 - 5_000, "publish prompt");
    add_assistant_for_shell(&db, "ses_root", "msg_call", "openai", "gpt-5.6-sol");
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
    let stored = authorship_note(repo, &commit).expect("publish must record authorship notes");
    assert!(stored.contains("\"provider\":\"openai\""), "stored note: {stored}");
    assert!(stored.contains("\"model\":\"gpt-5.6-sol\""), "stored note: {stored}");
    assert!(stored.contains("\"session_id\":\"ses_root\""), "stored note: {stored}");
    let remote_refs =
        String::from_utf8_lossy(&git_ok(remote.path(), &["for-each-ref", "refs/notes/authorship"]).stdout)
            .trim()
            .to_owned();
    assert_eq!(remote_refs, "", "authorship notes must not be pushed");

    let plain = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--commit", &commit, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&plain["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);

    let authored = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &commit, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&authored["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
}

// Squash integration unions the models that made the topic commits onto the
// resulting commit, keeping the private notes private.
#[test]
fn squash_finish_unions_topic_models_in_notes() {
    let (directory, _remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--note", "--no-fetch"]);
    let first = commit_at_time(repo, "a.txt", "a\n", "first change", BASE_TIME);
    let second = commit_at_time(repo, "b.txt", "b\n", "second change", BASE_TIME + 10);
    let first_short = first.chars().take(7).collect::<String>();
    let second_short = second.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p1", 1, BASE_TIME * 1000 - 5_000, "first topic prompt");
    add_assistant_for_shell(&db, "ses_root", "msg_call1", "openai", "gpt-5.6-sol");
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'first change'",
        0,
        &format!("[feature/x {first_short}] first change"),
    );
    db.prompt("ses_root", "msg_p2", 2, (BASE_TIME + 5) * 1000, "second topic prompt");
    add_assistant_for_shell(&db, "ses_root", "msg_call2", "anthropic", "claude-4");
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

    flow_ok(repo, home.path(), &["feature", "finish", "x", "--squash", "--no-fetch"]);
    let squash = head(repo);
    let stored = authorship_note(repo, &squash).expect("squash commit has authorship notes");
    assert!(stored.contains("openai/gpt-5.6-sol") || stored.contains("\"provider\":\"openai\""));
    assert!(stored.contains("anthropic"));
    assert!(stored.contains("claude-4"));

    let recalled = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &squash, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&recalled["commits"][0]), vec!["anthropic/claude-4".to_owned(), "openai/gpt-5.6-sol".to_owned()]);
}

// Mode none disables capture, lazy derivation, and automatic display in plain
// recall, while explicit --authorship still reads already-stored notes without
// deriving new ones.
#[test]
fn mode_none_disables_capture_and_derivation() {
    let (directory, _remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    git_ok(repo, &["config", "gitflow.authorship.mode", "none"]);
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--no-note", "--no-fetch"]);
    let commit = commit_at_time(repo, "a.txt", "a\n", "change", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_call", "openai", "gpt-5.6-sol");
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
    assert!(authorship_note(repo, &commit).is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));

    let plain = json_output(&flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    assert!(models(&plain["commits"][0]).is_empty());
    let recalled =
        json_output(&flow_ok(repo, home.path(), &["recall", "--authorship", "--format", "json", "--max-bytes", "0"]));
    assert!(models(&recalled["commits"][0]).is_empty());
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));
}

// Plain recall derives missing authorship notes in the default notes mode
// without pushing them, and existing private notes remain readable after
// switching to coauthor or none mode; no mode-switched read path derives new
// authorship notes.
#[test]
fn stored_authorship_remains_readable_when_mode_changes() {
    let (directory, remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--no-note", "--no-fetch"]);
    let first = commit_at_time(repo, "a.txt", "a\n", "first", BASE_TIME);
    let second = commit_at_time(repo, "b.txt", "b\n", "second", BASE_TIME + 10);
    let first_short = first.chars().take(7).collect::<String>();
    let second_short = second.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_call1", "openai", "gpt-5.6-sol");
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m first",
        0,
        &format!("[feature/x {first_short}] first"),
    );
    add_assistant_for_shell(&db, "ses_root", "msg_call2", "anthropic", "claude-4");
    db.shell(
        "ses_root",
        "msg_call2",
        (BASE_TIME + 10) * 1000 - 1_000,
        (BASE_TIME + 10) * 1000 + 1_000,
        "git commit -m second",
        0,
        &format!("[feature/x {second_short}] second"),
    );
    let home = db.close();

    let first_recall = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--commit", &first, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&first_recall["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
    let stored = authorship_note(repo, &first).expect("first note stored");
    let remote_authorship = git_ok(remote.path(), &["for-each-ref", "refs/notes/authorship"]).stdout;
    assert_eq!(String::from_utf8_lossy(&remote_authorship).trim(), "", "recall must never push authorship notes");

    git_ok(repo, &["config", "gitflow.authorship.mode", "coauthor"]);
    let first_coauthor = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--commit", &first, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&first_coauthor["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
    let second_coauthor = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &second, "--format", "json", "--max-bytes", "0"],
    ));
    assert!(models(&second_coauthor["commits"][0]).is_empty());
    assert!(authorship_note(repo, &second).is_none());

    git_ok(repo, &["config", "gitflow.authorship.mode", "none"]);
    let first_none_plain = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--commit", &first, "--format", "json", "--max-bytes", "0"],
    ));
    assert!(models(&first_none_plain["commits"][0]).is_empty());
    let first_none = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &first, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&first_none["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
    assert_eq!(authorship_note(repo, &first).as_deref(), Some(stored.as_str()));
}

// Rebase updates rewrite commit identities; authorship notes follow the
// rewritten commits by patch id so model provenance survives.
#[test]
fn update_rebase_maps_authorship_notes_to_rewritten_commits() {
    let directory = integrate_support::setup();
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--no-note", "--no-fetch"]);
    let original = commit_at_time(repo, "a.txt", "a\n", "topic change", BASE_TIME);
    let short = original.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_call", "openai", "gpt-5.6-sol");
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
    commit_at_time(repo, "develop.txt", "develop\n", "advance develop", BASE_TIME + 30);
    git_ok(repo, &["checkout", "feature/x"]);
    flow_ok(repo, home.path(), &["feature", "update", "x", "--rebase"]);
    let rebased = head(repo);
    assert_ne!(rebased, original);
    let stored = authorship_note(repo, &rebased).expect("rebased commit has authorship note");
    assert!(stored.contains("openai"));
    let recalled = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &rebased, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&recalled["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
}

// A note-anchor commit is a real commit created by an agent command, so both
// prompt and authorship capture attribute the start command to it.
#[test]
fn anchor_commits_receive_prompt_and_authorship_provenance() {
    let directory = repository();
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["init", "--defaults"]);
    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p1", 1, now_ms() - 20_000, "create a branch");
    add_assistant_for_shell(&db, "ses_root", "msg_start", "openai", "gpt-5.6-sol");
    db.shell(
        "ses_root",
        "msg_start",
        now_ms() - 5_000,
        now_ms() + 60_000,
        "git flow feature start anchor --note --no-fetch",
        0,
        "",
    );
    flow_ok(repo, db.data_home(), &["feature", "start", "anchor", "--note", "--no-fetch"]);
    let anchor = head(repo);
    let anchor_short = anchor.chars().take(7).collect::<String>();
    db.connection
        .execute(
            "UPDATE session_part SET data = json_set(data, '$.state.output', ?1) WHERE message_id = 'msg_start'",
            params![format!("[feature/anchor {anchor_short}] docs(git): note anchor for branch feature/anchor")],
        )
        .expect("record exact commit output for anchor");
    let home = db.close();
    let recalled = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--prompts", "--commit", &anchor, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(recalled["commits"][0]["prompts"], json!(["create a branch"]));
    assert_eq!(models(&recalled["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
}

// Release version-bump commits are mechanical and stay unattributed in both
// private notes capture and the public coauthor hook.
#[test]
fn release_bump_commits_are_not_attributed() {
    let (directory, _remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["feature", "start", "x", "--no-note", "--no-fetch"]);
    let bump = commit_at_time(repo, "package.json", "{}\n", "build: bump version to 1.2.3", BASE_TIME);
    let short = bump.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_call", "openai", "gpt-5.6-sol");
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'build: bump version to 1.2.3'",
        0,
        &format!("[feature/x {short}] build: bump version to 1.2.3"),
    );
    let home = db.close();
    flow_ok(repo, home.path(), &["feature", "publish", "x"]);
    assert!(authorship_note(repo, &bump).is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));

    let coauthor_repo = repository();
    flow_ok(coauthor_repo.path(), temp_dir().path(), &["init", "--defaults"]);
    git_ok(coauthor_repo.path(), &["config", "gitflow.authorship.mode", "coauthor"]);
    let db = PromptDb::new(coauthor_repo.path());
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_bump", "openai", "gpt-5.6-sol");
    db.shell(
        "ses_root",
        "msg_bump",
        now_ms() - 5_000,
        now_ms() + 60_000,
        "git commit -m 'build: bump version to 1.2.3'",
        0,
        "",
    );
    fs::write(coauthor_repo.path().join("package.json"), "{}\n").expect("write package metadata");
    git_ok(coauthor_repo.path(), &["add", "package.json"]);
    let data_home = db.data_home().to_str().expect("UTF-8 XDG_DATA_HOME").to_owned();
    let committed = command_with_env(
        "git",
        coauthor_repo.path(),
        &["commit", "-q", "-m", "build: bump version to 1.2.3"],
        &[("XDG_DATA_HOME", data_home.as_str())],
    );
    assert!(committed.status.success(), "{}", output_text(&committed));
    let message =
        String::from_utf8_lossy(&git_ok(coauthor_repo.path(), &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(!message.contains("Co-authored-by"), "bump commit was attributed: {message}");
}
