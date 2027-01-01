use super::*;
use crate::support;

// In coauthor mode the init-installed commit-msg hook adds the model's
// Co-authored-by trailer to an ordinary agent commit, plain recall and
// --authorship surface it as a model line (not body evidence), and no
// authorship note is written.
#[test]
fn coauthor_hook_attributes_ordinary_commit_without_notes() {
    let directory = repository();
    let repo = directory.path();
    flow_ok(repo, temp_dir().path(), &["init", "--defaults"]);
    git_ok(repo, &["config", "gitflow.authorship.mode", "coauthor"]);

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_commit", "openai", "gpt-5.6-sol");
    db.shell("ses_root", "msg_commit", now_ms() - 5_000, now_ms() + 60_000, "git commit -m 'coauthored change'", 0, "");
    fs::write(repo.join("coauthored.txt"), "change\n").expect("write commit file");
    git_ok(repo, &["add", "coauthored.txt"]);
    let data_home = db.data_home().to_str().expect("UTF-8 XDG_DATA_HOME").to_owned();
    let committed = command_with_env(
        "git",
        repo,
        &["commit", "-q", "-m", "coauthored change"],
        &[("XDG_DATA_HOME", data_home.as_str()), ("OPENCODE_SESSION_ID", "ses_root")],
    );
    assert!(committed.status.success(), "git commit failed: {}", output_text(&committed));
    let commit = head(repo);
    let message = String::from_utf8_lossy(&git_ok(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(
        message.contains("Co-authored-by: openai/gpt-5.6-sol <openai.gpt-5.6-sol@models.invalid>"),
        "missing model trailer: {message}"
    );
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));
    let home = db.close();

    let authored_output = flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &commit, "--format", "json", "--max-bytes", "0"],
    );
    let authored = json_output(&authored_output);
    assert_eq!(models(&authored["commits"][0]), vec!["openai/gpt-5.6-sol".to_owned()]);
    assert!(
        !output_text(&authored_output).contains("body/context: Co-authored-by"),
        "trailer leaked as evidence: {authored}"
    );
    let plain_output = flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]);
    let plain = json_output(&plain_output);
    assert_eq!(models(record(&plain, &commit)), vec!["openai/gpt-5.6-sol".to_owned()]);
    assert!(!output_text(&plain_output).contains("Co-authored-by"));
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));
}

// Init preserves an existing commit-msg hook by chaining it, and re-running
// init updates the wrapper without losing the preserved hook.
#[cfg(unix)]
#[test]
fn init_chains_existing_commit_msg_hook() {
    use std::os::unix::fs::PermissionsExt;

    let directory = repository();
    let repo = directory.path();
    let hooks = repo.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("create hooks directory");
    let existing = hooks.join("commit-msg");
    fs::write(&existing, "#!/bin/sh\nprintf '\\nExisting-Hook: ran\\n' >> \"$1\"\n").expect("write existing hook");
    let mut permissions = fs::metadata(&existing).expect("inspect existing hook").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&existing, permissions).expect("make existing hook executable");

    flow_ok(repo, temp_dir().path(), &["init", "--defaults"]);
    flow_ok(repo, temp_dir().path(), &["init", "--defaults", "--force"]);
    assert!(hooks.join("commit-msg.pre-git-flow").is_file(), "existing hook was not preserved");
    let script = fs::read_to_string(&existing).expect("read installed hook");
    assert!(script.contains("# git-flow authorship hook"));
}

// Squash finish in coauthor mode carries the union of topic commit trailers
// into the new commit without writing private notes.
#[test]
fn coauthor_squash_finish_carries_union_of_topic_trailers() {
    let (directory, _remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    git_ok(repo, &["config", "gitflow.authorship.mode", "coauthor"]);
    let db = PromptDb::new(repo);
    flow_ok(repo, db.data_home(), &["feature", "start", "x", "--no-note", "--no-fetch"]);

    let first_start = now_ms() - 30_000;
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_first", "openai", "gpt-5.6-sol");
    db.shell("ses_root", "msg_first", first_start, now_ms() + 60_000, "git commit -m 'first change'", 0, "");
    fs::write(repo.join("a.txt"), "a\n").expect("write first file");
    git_ok(repo, &["add", "a.txt"]);
    let data_home = db.data_home().to_str().expect("UTF-8 XDG_DATA_HOME").to_owned();
    let first_commit = command_with_env(
        "git",
        repo,
        &["commit", "-q", "-m", "first change"],
        &[("XDG_DATA_HOME", data_home.as_str()), ("OPENCODE_SESSION_ID", "ses_root")],
    );
    assert!(first_commit.status.success(), "{}", output_text(&first_commit));

    add_assistant_for_shell(&db, "ses_root", "msg_second", "anthropic", "claude-4");
    db.shell("ses_root", "msg_second", now_ms() - 1_000, now_ms() + 60_000, "git commit -m 'second change'", 0, "");
    fs::write(repo.join("b.txt"), "b\n").expect("write second file");
    git_ok(repo, &["add", "b.txt"]);
    let second_commit = command_with_env(
        "git",
        repo,
        &["commit", "-q", "-m", "second change"],
        &[("XDG_DATA_HOME", data_home.as_str()), ("OPENCODE_SESSION_ID", "ses_root")],
    );
    assert!(second_commit.status.success(), "{}", output_text(&second_commit));

    flow_ok(repo, db.data_home(), &["feature", "finish", "x", "--squash", "--no-fetch"]);
    let home = db.close();
    let squash = head(repo);
    let message = String::from_utf8_lossy(&git_ok(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(message.contains("openai/gpt-5.6-sol"), "squash message missing first model: {message}");
    assert!(message.contains("anthropic/claude-4"), "squash message missing second model: {message}");
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));

    let recalled = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &squash, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&recalled["commits"][0]), vec!["anthropic/claude-4".to_owned(), "openai/gpt-5.6-sol".to_owned()]);
}

// Merge finish in coauthor mode puts the union of topic models on the merge
// commit as well, instead of replacing it with only the finishing model.
#[test]
fn coauthor_merge_finish_carries_union_of_topic_trailers() {
    let (directory, _remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    git_ok(repo, &["config", "gitflow.authorship.mode", "coauthor"]);
    let db = PromptDb::new(repo);
    flow_ok(repo, db.data_home(), &["feature", "start", "x", "--no-note", "--no-fetch"]);
    db.session("ses_root", None);
    add_assistant_for_shell(&db, "ses_root", "msg_first", "openai", "gpt-5.6-sol");
    db.shell("ses_root", "msg_first", now_ms() - 30_000, now_ms() + 60_000, "git commit -m 'first change'", 0, "");
    fs::write(repo.join("a.txt"), "a\n").expect("write first file");
    git_ok(repo, &["add", "a.txt"]);
    let data_home = db.data_home().to_str().expect("UTF-8 XDG_DATA_HOME").to_owned();
    let first_commit = command_with_env(
        "git",
        repo,
        &["commit", "-q", "-m", "first change"],
        &[("XDG_DATA_HOME", data_home.as_str()), ("OPENCODE_SESSION_ID", "ses_root")],
    );
    assert!(first_commit.status.success(), "{}", output_text(&first_commit));
    add_assistant_for_shell(&db, "ses_root", "msg_second", "anthropic", "claude-4");
    db.shell("ses_root", "msg_second", now_ms() - 1_000, now_ms() + 60_000, "git commit -m 'second change'", 0, "");
    fs::write(repo.join("b.txt"), "b\n").expect("write second file");
    git_ok(repo, &["add", "b.txt"]);
    let second_commit = command_with_env(
        "git",
        repo,
        &["commit", "-q", "-m", "second change"],
        &[("XDG_DATA_HOME", data_home.as_str()), ("OPENCODE_SESSION_ID", "ses_root")],
    );
    assert!(second_commit.status.success(), "{}", output_text(&second_commit));

    flow_ok(repo, db.data_home(), &["feature", "finish", "x", "--no-ff", "--no-fetch"]);
    let home = db.close();
    let merge_commit = head(repo);
    let message = String::from_utf8_lossy(&git_ok(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(message.contains("openai/gpt-5.6-sol"), "merge message missing first model: {message}");
    assert!(message.contains("anthropic/claude-4"), "merge message missing second model: {message}");
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));
    let recalled = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--authorship", "--commit", &merge_commit, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(models(&recalled["commits"][0]), vec!["anthropic/claude-4".to_owned(), "openai/gpt-5.6-sol".to_owned()]);
}
