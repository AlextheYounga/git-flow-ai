use super::*;
use crate::support;

// Prompt recording is enabled by default, so plain recall must derive and show
// prompts, storing them in the local-only refs/notes/prompts ref without
// pushing them anywhere. Explicitly disabling recording must hide prompts from
// plain recall and prevent derivation, while explicit --prompts still reads
// already-stored notes without capturing new ones. Status stays read-only.
#[test]
fn plain_recall_includes_prompts_by_default_and_honors_disable_setting() {
    let (directory, remote) = support::repository_with_remote("origin");
    let repo = directory.path();
    let first = commit_at_time(repo, "a.txt", "a\n", "first prompt", BASE_TIME);
    let second = commit_at_time(repo, "b.txt", "b\n", "second prompt", BASE_TIME + 10);
    let first_short = first.chars().take(7).collect::<String>();
    let second_short = second.chars().take(7).collect::<String>();

    let db = PromptDb::new(repo);
    db.session("ses_root", None);
    db.prompt("ses_root", "msg_p0", 1, BASE_TIME * 1000 - 5_000, "first prompt text");
    db.shell(
        "ses_root",
        "msg_call1",
        BASE_TIME * 1000 - 1_000,
        BASE_TIME * 1000 + 1_000,
        "git commit -m 'first prompt'",
        0,
        &format!("[main {first_short}] first prompt"),
    );
    db.prompt("ses_root", "msg_p1", 2, (BASE_TIME + 5) * 1000, "second prompt text");
    db.shell(
        "ses_root",
        "msg_call2",
        (BASE_TIME + 10) * 1000 - 1_000,
        (BASE_TIME + 10) * 1000 + 1_000,
        "git commit -m 'second prompt'",
        0,
        &format!("[main {second_short}] second prompt"),
    );
    let home = db.close();
    let before_status = git_ok(repo, &["status", "--porcelain"]).stdout;

    // `git flow status` must stay strictly read-only: it must not derive or
    // write prompt/authorship provenance even though recall now does by default.
    flow_ok(repo, home.path(), &["status"]);
    assert!(!notes_ref_exists(repo, "refs/notes/prompts"));
    assert!(!notes_ref_exists(repo, "refs/notes/authorship"));
    assert_eq!(git_ok(repo, &["status", "--porcelain"]).stdout, before_status);

    // Plain recall's default refresh captures only the selected commit here,
    // leaving the second one unrecorded for the disabled-path assertions.
    let first_default = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--commit", &first, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(record(&first_default, &first)["prompts"], json!(["first prompt text"]));
    assert!(prompt_note(repo, &first).is_some());
    assert!(prompt_note(repo, &second).is_none());

    let remote_prompts = git_ok(remote.path(), &["for-each-ref", "refs/notes/prompts"]).stdout;
    assert_eq!(String::from_utf8_lossy(&remote_prompts).trim(), "", "recall must never push prompt notes");
    let remote_authorship = git_ok(remote.path(), &["for-each-ref", "refs/notes/authorship"]).stdout;
    assert_eq!(String::from_utf8_lossy(&remote_authorship).trim(), "", "recall must never push authorship notes");

    git_ok(repo, &["config", "gitflow.prompts.enabled", "false"]);
    let disabled = json_output(&flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    assert!(record(&disabled, &first).get("prompts").is_none(), "plain recall must hide prompts when disabled");
    assert!(record(&disabled, &second).get("prompts").is_none());
    assert!(prompt_note(repo, &second).is_none(), "plain recall must not derive prompts when disabled");

    let explicit_first = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--commit", &first, "--format", "json", "--max-bytes", "0"],
    ));
    assert_eq!(record(&explicit_first, &first)["prompts"], json!(["first prompt text"]));
    let explicit_second = json_output(&flow_ok(
        repo,
        home.path(),
        &["recall", "--prompts", "--commit", &second, "--format", "json", "--max-bytes", "0"],
    ));
    assert!(record(&explicit_second, &second).get("prompts").is_none());
    assert!(prompt_note(repo, &second).is_none(), "explicit --prompts must not capture while disabled");

    git_ok(repo, &["config", "--unset", "gitflow.prompts.enabled"]);
    let reenabled = json_output(&flow_ok(repo, home.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    assert_eq!(record(&reenabled, &first)["prompts"], json!(["first prompt text"]));
    assert_eq!(record(&reenabled, &second)["prompts"], json!(["second prompt text"]));
    assert!(prompt_note(repo, &second).is_some(), "plain recall must refresh missing prompts by default");
    assert_eq!(git_ok(repo, &["status", "--porcelain"]).stdout, before_status);
}
