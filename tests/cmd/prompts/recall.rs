use super::*;
use crate::integrate_support;
use std::fs;

// Plain recall derives and displays prompts by default, caps display at 4 KiB
// while storing complete text, and --full lifts the per-prompt display cap.
#[test]
fn recall_prompts_stores_full_prompt_and_bounds_display() {
    let directory = repository();
    let repo = directory.path();
    let long_prompt = format!("{}END-MARKER", "x".repeat(5_000));
    let commit = commit_at_time(repo, "change.txt", "change\n", "feat: change", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p1", 1, BASE_TIME * 1000 - 5_000, &long_prompt);
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'feat: change'",
        0,
        &format!("[main {short}] feat: change"),
    );
    let home = db.close();

    let before_status = git_ok(repo, &["status", "--porcelain"]).stdout;

    let plain = flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]);
    let plain_json = json_output(&plain);
    let displayed = record(&plain_json, &commit)["prompts"][0].as_str().expect("prompt string");
    assert!(displayed.len() <= 4096, "displayed prompt was {}", displayed.len());
    assert!(displayed.ends_with("… [truncated]"));
    assert!(!displayed.contains("END-MARKER"));
    assert!(!output_text(&plain).contains("END-MARKER"));
    assert!(!notes_ref_exists(repo, "refs/notes/commits"));
    assert_eq!(git_ok(repo, &["status", "--porcelain"]).stdout, before_status);

    let stored = prompt_note(repo, &commit).expect("prompt note must be stored");
    assert!(stored.contains(&long_prompt), "stored note must keep full text");
    assert!(stored.contains("msg_p1"));
    assert!(stored.contains("ses_root"));

    let full = flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--commit", &commit, "--full", "--format", "json", "--max-bytes", "0"],
    );
    assert_eq!(json_output(&full)["commits"][0]["prompts"][0], long_prompt);

    let text = flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--commit", &commit, "--format", "text", "--max-bytes", "0"],
    );
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains("  prompt: xxxx"));
    assert!(!text.contains("END-MARKER"));
    assert_eq!(git_ok(repo, &["status", "--porcelain"]).stdout, before_status);
}

// Secrets are masked before prompt text is written into a git note object;
// the original prompt text stays untouched in OpenCode's database.
#[test]
fn recall_prompts_masks_basic_secrets_before_storage() {
    let directory = repository();
    let repo = directory.path();
    let commit = commit_at_time(repo, "change.txt", "change\n", "feat: secret", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();
    let prompt = "openai sk-ant-abcdefghijklmnopqrstuvwxyz123456 aws AKIAABCDEFGHIJKLMNOP github ghp_abcdefghijklmnopqrstuvwxyz0123456789 jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----\nkeep sk-short and normal text";

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p1", 1, BASE_TIME * 1000 - 5_000, prompt);
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'feat: secret'",
        0,
        &format!("[main {short}] feat: secret"),
    );
    let home = db.close();

    flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json"]);
    let stored = prompt_note(repo, &commit).expect("prompt note");
    assert_eq!(stored.matches("[redacted]").count(), 5, "note: {stored}");
    for secret in [
        "sk-ant-abcdef",
        "AKIAABCDEFGHIJKLMNOP",
        "ghp_abcdef",
        "eyJhbGciOiJIUzI1NiJ9",
        "BEGIN RSA PRIVATE KEY",
        "MIIEow",
    ] {
        assert!(!stored.contains(secret), "secret leaked: {secret}");
    }
    assert!(stored.contains("keep sk-short and normal text"));

    let connection = Connection::open(home.path().join("opencode").join("opencode.db")).expect("reopen OpenCode DB");
    let original: String = connection
        .query_row("SELECT json_extract(data, '$.text') FROM session_message WHERE id = 'msg_p1'", [], |row| row.get(0))
        .expect("read original prompt");
    assert_eq!(original, prompt);
}

// Prompt windows are per root session: prompts are split at the previous
// commit-producing call, child-session commits use the root session's prompts,
// and prompts after the last commit stay unattached.
#[test]
fn recall_prompts_attributes_session_windows_across_child_sessions() {
    let directory = repository();
    let repo = directory.path();
    let first = commit_at_time(repo, "a.txt", "a\n", "first", BASE_TIME);
    let second = commit_at_time(repo, "b.txt", "b\n", "second", BASE_TIME + 10);
    let first_short = first.chars().take(7).collect::<String>();
    let second_short = second.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.session("ses_child", Some("ses_root"));
    db.prompt("ses_root", "msg_p0", 1, BASE_TIME * 1000 - 5_000, "first prompt");
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m first",
        0,
        &format!("[main {first_short}] first"),
    );
    db.prompt("ses_root", "msg_p1", 2, (BASE_TIME + 5) * 1000, "steering prompt");
    db.prompt("ses_root", "msg_p2", 3, (BASE_TIME + 8) * 1000, "second prompt");
    db.shell(
        "ses_child",
        "msg_call2",
        (BASE_TIME + 10) * 1000 - 1_000,
        (BASE_TIME + 10) * 1000 + 1_000,
        "git commit -m second",
        0,
        &format!("[main {second_short}] second"),
    );
    db.prompt("ses_root", "msg_p3", 4, (BASE_TIME + 15) * 1000, "after commit");
    let home = db.close();

    let result =
        json_output(&flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", "0"]));
    assert_eq!(record(&result, &first)["prompts"], json!(["first prompt"]));
    assert_eq!(record(&result, &second)["prompts"], json!(["second prompt", "steering prompt"]));
    assert!(
        !output_text(&flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", "0"],))
            .contains("after commit")
    );

    let second_note = prompt_note(repo, &second).expect("second prompt note");
    assert!(second_note.contains("\"session_id\":\"ses_root\""));
    assert!(second_note.contains("\"message_id\":\"msg_p1\""));
    assert!(second_note.contains("\"message_id\":\"msg_p2\""));
}

// Deriving prompts for a single commit still respects the previous
// commit-producing call in that session rather than attributing the whole
// session to the requested commit.
#[test]
fn recall_prompts_for_single_commit_uses_previous_commit_boundary() {
    let directory = repository();
    let repo = directory.path();
    let first = commit_at_time(repo, "a.txt", "a\n", "first", BASE_TIME);
    let second = commit_at_time(repo, "b.txt", "b\n", "second", BASE_TIME + 10);
    let first_short = first.chars().take(7).collect::<String>();
    let second_short = second.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p0", 1, BASE_TIME * 1000 - 5_000, "first prompt");
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m first",
        0,
        &format!("[main {first_short}] first"),
    );
    db.prompt("ses_root", "msg_p1", 2, (BASE_TIME + 5) * 1000, "second prompt");
    db.shell(
        "ses_root",
        "msg_call2",
        (BASE_TIME + 10) * 1000 - 1_000,
        (BASE_TIME + 10) * 1000 + 1_000,
        "git commit -m second",
        0,
        &format!("[main {second_short}] second"),
    );
    let home = db.close();

    let result = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--commit", &second, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(result["commits"][0]["prompts"], json!(["second prompt"]));
    assert!(prompt_note(repo, &first).is_none());
}

// Prompt recording respects gitflow.prompts.enabled: plain recall hides prompts
// and does not derive when disabled, explicit --prompts still reads
// already-stored local notes without new capture, unmatched commits never get
// fabricated prompts, and display keeps working when OpenCode is unavailable.
#[test]
fn recall_prompts_honors_config_and_omits_missing_prompts() {
    let directory = repository();
    let repo = directory.path();
    let prompted = commit_at_time(repo, "a.txt", "a\n", "with prompt", BASE_TIME);
    let human = commit_at_time(repo, "b.txt", "b\n", "human commit", BASE_TIME + 10);
    let short = prompted.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p0", 1, BASE_TIME * 1000 - 5_000, "recorded prompt");
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'with prompt'",
        0,
        &format!("[main {short}] with prompt"),
    );
    let home = db.close();

    git_ok(repo, &["config", "gitflow.prompts.enabled", "false"]);
    let plain_disabled = json_output(&flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    assert!(record(&plain_disabled, &prompted).get("prompts").is_none());
    assert!(record(&plain_disabled, &human).get("prompts").is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/prompts"));
    let disabled =
        json_output(&flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", "0"]));
    assert!(record(&disabled, &prompted).get("prompts").is_none());
    assert!(record(&disabled, &human).get("prompts").is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/prompts"));

    git_ok(repo, &["config", "--unset", "gitflow.prompts.enabled"]);
    git_ok(repo, &["config", "--file", ".gitflow", "gitflow.prompts.enabled", "false"]);
    let plain_shared_disabled =
        json_output(&flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    assert!(record(&plain_shared_disabled, &prompted).get("prompts").is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/prompts"));
    let shared_disabled =
        json_output(&flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", "0"]));
    assert!(record(&shared_disabled, &prompted).get("prompts").is_none());
    assert!(!notes_ref_exists(repo, "refs/notes/prompts"));
    fs::remove_file(repo.join(".gitflow")).expect("remove shared config");

    git_ok(repo, &["config", "gitflow.prompts.enabled", "false"]);
    let saved = "{\"harness\":\"opencode\",\"session_id\":\"ses_root\",\"message_id\":\"msg_saved\",\"time\":1,\"text\":\"saved prompt\"}\n";
    let added = command_with_env(
        "git",
        repo,
        &["notes", "--ref=refs/notes/prompts", "add", "-m", saved.trim(), &prompted],
        &[],
    );
    assert!(added.status.success());

    let plain_stored_disabled =
        json_output(&flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    assert!(record(&plain_stored_disabled, &prompted).get("prompts").is_none());
    let stored_disabled =
        json_output(&flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", "0"]));
    assert_eq!(record(&stored_disabled, &prompted)["prompts"], json!(["saved prompt"]));
    assert!(record(&stored_disabled, &human).get("prompts").is_none());

    git_ok(repo, &["config", "--unset", "gitflow.prompts.enabled"]);
    let empty_home = tempfile::tempdir().expect("create empty XDG_DATA_HOME");
    let offline = flow_ok(repo, empty_home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", "0"]);
    let offline_json = json_output(&offline);
    assert_eq!(record(&offline_json, &prompted)["prompts"], json!(["saved prompt"]));
    assert!(record(&offline_json, &human).get("prompts").is_none());
    let plain_offline = flow_ok(repo, empty_home.path(), &["recall", "--format", "json", "--max-bytes", "0"]);
    let plain_offline_json = json_output(&plain_offline);
    assert_eq!(record(&plain_offline_json, &prompted)["prompts"], json!(["saved prompt"]));
    assert!(record(&plain_offline_json, &human).get("prompts").is_none());
}

// The output budget applies to prompts included by default as well as to
// explicit --prompts, omitting whole prompts and reporting the omission.
#[test]
fn recall_prompts_respects_the_output_budget() {
    let directory = repository();
    let repo = directory.path();
    let commit = commit_at_time(repo, "a.txt", "a\n", "budgeted", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();
    let first = format!("{}ONE", "p".repeat(200));
    let second = format!("{}TWO", "q".repeat(200));

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p1", 1, BASE_TIME * 1000 - 4_000, &first);
    db.prompt("ses_root", "msg_p2", 2, BASE_TIME * 1000 - 3_000, &second);
    db.shell(
        "ses_root",
        "msg_call",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m budgeted",
        0,
        &format!("[main {short}] budgeted"),
    );
    let home = db.close();

    flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]);
    git_ok(repo, &["config", "gitflow.prompts.enabled", "false"]);
    let base = flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]);
    git_ok(repo, &["config", "--unset", "gitflow.prompts.enabled"]);
    let full = flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]);
    assert!(full.stdout.len() > base.stdout.len());
    let budget = base.stdout.len() + 320;
    let budget_arg = budget.to_string();
    let limited = flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", &budget_arg]);
    assert!(limited.stdout.len() <= budget);
    let limited_json = json_output(&limited);
    assert_eq!(limited_json["coverage"]["truncated"], true);
    assert_eq!(limited_json["coverage"]["omitted_prompts"], 1);
    assert_eq!(limited_json["commits"][0]["prompts"], json!([second]));
    let explicit_limited =
        flow_ok(repo, home.path(), &["recall", "--prompts", "--format", "json", "--max-bytes", &budget_arg]);
    assert!(explicit_limited.stdout.len() <= budget);
    let explicit_json = json_output(&explicit_limited);
    assert_eq!(explicit_json["coverage"]["truncated"], true);
    assert_eq!(explicit_json["coverage"]["omitted_prompts"], 1);
    assert_eq!(explicit_json["commits"][0]["prompts"], json!([second]));
}

// A prompt session whose working directory is a linked worktree is found when
// prompt notes are derived from another worktree of the same repository.
#[test]
fn recall_prompts_finds_sessions_in_linked_worktrees() {
    let directory = integrate_support::setup();
    let repo = directory.path();
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/x");
    let destination_arg = destination.to_str().expect("UTF-8 worktree path");
    flow_ok(
        repo,
        temp_dir().path(),
        &["feature", "start", "x", "--note", "--no-fetch", "--worktree-path", destination_arg],
    );
    let commit = commit_at_time(&destination, "a.txt", "a\n", "worktree change", BASE_TIME);
    let short = commit.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session_in("ses_root", None, &destination);
    db.prompt("ses_root", "msg_p1", 1, BASE_TIME * 1000 - 5_000, "worktree prompt");
    db.shell_in(
        "ses_root",
        "msg_call",
        &destination,
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'worktree change'",
        0,
        &format!("[feature/x {short}] worktree change"),
    );
    let home = db.close();

    let result = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--commit", &commit, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(result["commits"][0]["prompts"], json!(["worktree prompt"]));

    let branch_result = json_output(&flow_ok(
        &destination,
        home.path(),
        &["recall", "--prompts", "--format", "json", "--max-bytes", "0"],
    ));
    let anchor = branch_result["commits"]
        .as_array()
        .expect("commits array")
        .iter()
        .find(|record| {
            record["subject"].as_str().is_some_and(|subject| subject.starts_with("docs(git): note anchor for branch "))
        })
        .expect("branch anchor should be included");
    assert!(anchor.get("prompts").is_none(), "an anchor with no matched shell call has no prompts: {anchor}");
    assert_eq!(record(&branch_result, &commit)["prompts"], json!(["worktree prompt"]));
}
