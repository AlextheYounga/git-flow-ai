use std::fs;
use std::path::Path;
use std::process::Output;
use std::thread;

use super::support::{git, git_flow, git_flow_with_input, initialize, repository};

const LOCAL_REF: &str = "refs/notes/messages/local";

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

fn rev(directory: &Path, reference: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["rev-parse", reference]).stdout).trim().to_owned()
}

fn ref_exists(directory: &Path, reference: &str) -> bool {
    !String::from_utf8_lossy(&git(directory, &["for-each-ref", "--format=%(refname)", reference]).stdout)
        .trim()
        .is_empty()
}

fn note_text(directory: &Path, reference: &str, commit: &str) -> String {
    let output = git(directory, &["notes", &format!("--ref={reference}"), "show", commit]);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn commit(directory: &Path, file: &str, contents: &str, message: &str) {
    fs::write(directory.join(file), contents).expect("write committed file");
    git(directory, &["add", file]);
    git(directory, &["commit", "-m", message]);
}

fn message_id(directory: &Path, branch: &str, body: &str) -> String {
    let listed = ok(&git_flow(directory, &["messages", "list", "--branch", branch, "--all", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&listed).expect("message list JSON");
    value["messages"]
        .as_array()
        .expect("messages array")
        .iter()
        .find(|message| message["body"] == body)
        .and_then(|message| message["id"].as_str())
        .expect("message with body")
        .to_owned()
}

// Messages are Git notes on existing commits of the recipient branch. Sending
// leaves commit IDs, branch refs, the index, and the worktree untouched; each
// note records its target branch so branches sharing a commit see only their
// own messages, and advancing the branch keeps earlier messages discoverable.
#[test]
fn messages_attach_to_recipient_branch_commits_and_survive_branch_advances() {
    let directory = repository();
    initialize(directory.path());
    ok(&git_flow(directory.path(), &["feature", "start", "checkout", "--no-fetch", "--no-note"]));
    commit(directory.path(), "checkout.txt", "checkout\n", "feat(checkout): add checkout");
    let target = rev(directory.path(), "HEAD");
    let develop_before = rev(directory.path(), "develop");
    fs::write(directory.path().join("wip.txt"), "untracked\n").expect("write worktree file");

    let sent = ok(&git_flow_with_input(
        directory.path(),
        &["messages", "send", "--branch", "feature/checkout", "-"],
        "Checkout should use discount_rate_bps.\nSecond line.",
    ));
    assert!(sent.contains("Sent message"), "send output: {sent}");
    assert!(sent.contains(LOCAL_REF), "send should identify notes ref: {sent}");
    assert_eq!(rev(directory.path(), "HEAD"), target, "sending must not create or move commits");
    assert_eq!(rev(directory.path(), "develop"), develop_before, "sending must not move develop");
    assert_eq!(rev(directory.path(), "refs/heads/feature/checkout"), target);
    assert!(!ref_exists(directory.path(), "refs/heads/git-flow/messages"), "old message trunk must not be used");
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout).trim(),
        "feature/checkout"
    );
    assert!(String::from_utf8_lossy(&git(directory.path(), &["status", "--porcelain"]).stdout).contains("?? wip.txt"));
    let note = note_text(directory.path(), LOCAL_REF, &target);
    assert!(note.contains("\"record\":\"message\""), "note record: {note}");
    assert!(note.contains("Checkout should use discount_rate_bps.\\nSecond line."), "note body: {note}");
    assert!(note.contains("feature/checkout"), "note branch: {note}");

    git(directory.path(), &["branch", "feature/shared", &target]);
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/shared", "Shared commit message"]));
    let checkout_list = ok(&git_flow(directory.path(), &["messages", "list", "--json"]));
    let checkout_value: serde_json::Value = serde_json::from_str(&checkout_list).expect("checkout list JSON");
    assert_eq!(checkout_value["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(checkout_value["messages"][0]["body"], "Checkout should use discount_rate_bps.\nSecond line.");
    assert_eq!(checkout_value["messages"][0]["branch"], "feature/checkout");
    let shared_status = ok(&git_flow(directory.path(), &["status", "feature/shared", "--json"]));
    let shared_value: serde_json::Value = serde_json::from_str(&shared_status).expect("shared status JSON");
    assert_eq!(shared_value["messages"]["pending"]["total"], 1);
    assert_eq!(shared_value["messages"]["pending"]["entries"][0]["body"], "Shared commit message");

    let notes_before = rev(directory.path(), LOCAL_REF);
    let recall = ok(&git_flow(directory.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    let recall_value: serde_json::Value = serde_json::from_str(&recall).expect("recall JSON");
    assert_eq!(recall_value["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(recall_value["messages"][0]["body"], "Checkout should use discount_rate_bps.\nSecond line.");
    assert_eq!(recall_value["messages"][0]["commit"], target);
    let status = ok(&git_flow(directory.path(), &["status", "--json"]));
    let status_value: serde_json::Value = serde_json::from_str(&status).expect("status JSON");
    assert_eq!(status_value["messages"]["branch"], "feature/checkout");
    assert_eq!(status_value["messages"]["pending"]["total"], 1);
    assert_eq!(status_value["messages"]["pending"]["entries"][0]["external"], false);
    assert_eq!(rev(directory.path(), LOCAL_REF), notes_before, "status and recall must not mutate message notes");

    commit(directory.path(), "later.txt", "later\n", "feat(checkout): advance branch");
    let later = rev(directory.path(), "HEAD");
    assert_ne!(later, target);
    let advanced_status = ok(&git_flow(directory.path(), &["status", "--json"]));
    let advanced_value: serde_json::Value = serde_json::from_str(&advanced_status).expect("advanced status JSON");
    assert_eq!(advanced_value["messages"]["pending"]["total"], 1, "earlier branch message must remain visible");
    let advanced_recall = ok(&git_flow(directory.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
    let advanced_recall_value: serde_json::Value = serde_json::from_str(&advanced_recall).expect("advanced recall");
    assert_eq!(advanced_recall_value["messages"][0]["commit"], target);
}

// Replying acknowledges the original and sends a reply to the sender's branch;
// deleting hides only the selected message, records handling, and leaves other
// messages on the same commit untouched. Replies target the sender's current
// branch tip and become pending there.
#[test]
fn reply_and_delete_acknowledge_messages_without_affecting_other_messages() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    ok(&git_flow(directory.path(), &["feature", "start", "alice", "--no-fetch", "--no-note"]));
    commit(directory.path(), "alice.txt", "alice\n", "feat(alice): first");
    git(directory.path(), &["checkout", "-q", "develop"]);
    ok(&git_flow(directory.path(), &["feature", "start", "bob", "--no-fetch", "--no-note"]));
    commit(directory.path(), "bob.txt", "bob\n", "feat(bob): first");
    let bob_tip = rev(directory.path(), "HEAD");

    git(directory.path(), &["checkout", "-q", "feature/alice"]);
    let first = ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/bob", "First request"]));
    let second = ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/bob", "Second request"]));
    assert!(first.contains("Sent message") && second.contains("Sent message"));
    let first_id = message_id(directory.path(), "feature/bob", "First request");
    let second_id = message_id(directory.path(), "feature/bob", "Second request");
    commit(directory.path(), "alice2.txt", "alice2\n", "feat(alice): second");
    let alice_tip = rev(directory.path(), "HEAD");

    git(directory.path(), &["checkout", "-q", "feature/bob"]);
    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    let replied = ok(&git_flow(directory.path(), &["messages", "reply", &first_id[..16], "Use discount_rate_bps"]));
    assert!(replied.contains("Replied to message"), "reply output: {replied}");
    assert!(replied.contains("feature/alice"), "reply should target sender branch: {replied}");
    let reply_id = message_id(directory.path(), "feature/alice", "Use discount_rate_bps");
    let reply_note = note_text(directory.path(), LOCAL_REF, &alice_tip);
    assert!(reply_note.contains("Use discount_rate_bps"), "reply note on sender tip: {reply_note}");
    assert!(reply_note.contains(&format!("\"in_reply_to\":\"{first_id}\"")), "reply thread: {reply_note}");
    assert!(reply_note.contains("bob@example.org"), "reply sender: {reply_note}");

    let bob_pending = ok(&git_flow(directory.path(), &["messages", "list"]));
    assert!(!bob_pending.contains("First request"), "replied message must be hidden: {bob_pending}");
    assert!(bob_pending.contains("Second request"), "other messages must remain pending: {bob_pending}");
    let bob_all = ok(&git_flow(directory.path(), &["messages", "list", "--all", "--json"]));
    let bob_all_value: serde_json::Value = serde_json::from_str(&bob_all).expect("list all JSON");
    let first_entry = bob_all_value["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|message| message["id"] == first_id.as_str())
        .expect("first message");
    assert_eq!(first_entry["handled"]["action"], "replied");
    assert_eq!(first_entry["handled"]["by"], "bob@example.org");
    assert_eq!(first_entry["handled"]["reply_id"], reply_id.as_str());
    let original_note = note_text(directory.path(), LOCAL_REF, &bob_tip);
    assert!(original_note.contains("First request") && original_note.contains("Second request"));

    let deleted = ok(&git_flow(directory.path(), &["messages", "delete", &second_id[..16]]));
    assert!(deleted.contains("Deleted message"), "delete output: {deleted}");
    let before_duplicate = rev(directory.path(), LOCAL_REF);
    let duplicate = ok(&git_flow(directory.path(), &["messages", "delete", &second_id[..16]]));
    assert!(duplicate.contains("already handled"), "duplicate delete output: {duplicate}");
    assert_eq!(rev(directory.path(), LOCAL_REF), before_duplicate, "duplicate delete must not rewrite notes");
    let empty = ok(&git_flow(directory.path(), &["messages", "list"]));
    assert!(empty.contains("No pending messages for branch 'feature/bob'"), "bob list: {empty}");
    let all_after = ok(&git_flow(directory.path(), &["messages", "list", "--all", "--json"]));
    let after_value: serde_json::Value = serde_json::from_str(&all_after).expect("list all after delete");
    let second_entry = after_value["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|message| message["id"] == second_id.as_str())
        .expect("second message");
    assert_eq!(second_entry["handled"]["action"], "deleted");
    assert_eq!(second_entry["handled"]["by"], "bob@example.org");
    let first_after = after_value["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|message| message["id"] == first_id.as_str())
        .expect("first message after delete");
    assert_eq!(first_after["handled"]["action"], "replied", "deleting one message must not change another");

    git(directory.path(), &["checkout", "-q", "feature/alice"]);
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    let alice_status = ok(&git_flow(directory.path(), &["status", "--json"]));
    let alice_status_value: serde_json::Value = serde_json::from_str(&alice_status).expect("alice status JSON");
    assert_eq!(alice_status_value["messages"]["pending"]["total"], 1);
    assert_eq!(alice_status_value["messages"]["pending"]["entries"][0]["body"], "Use discount_rate_bps");
    assert_eq!(alice_status_value["messages"]["pending"]["entries"][0]["in_reply_to"], first_id);

    let invalid = git_flow(directory.path(), &["messages", "send", "--branch", "feature/bob", ""]);
    assert!(!invalid.status.success(), "empty message must fail: {}", text(&invalid));
    let missing_branch = git_flow(directory.path(), &["messages", "send", "--branch", "feature/missing", "hello"]);
    assert!(!missing_branch.status.success(), "missing branch must fail: {}", text(&missing_branch));
}

// Several processes sending to the same branch commit must not overwrite one
// another's note records; every message remains pending with its own ID.
#[test]
fn concurrent_local_sends_on_the_same_commit_preserve_every_message() {
    let directory = repository();
    initialize(directory.path());
    let path = directory.path().to_path_buf();
    thread::scope(|scope| {
        let handles = (0..4)
            .map(|index| {
                let path = path.clone();
                scope.spawn(move || {
                    let body = format!("Concurrent message {index}");
                    let output = git_flow(&path, &["messages", "send", "--branch", "develop", &body]);
                    assert!(output.status.success(), "concurrent send failed: {}", text(&output));
                })
            })
            .collect::<Vec<_>>();
        for handle in handles {
            handle.join().expect("join concurrent sender");
        }
    });
    let listed = ok(&git_flow(directory.path(), &["messages", "list", "--branch", "develop", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&listed).expect("message list JSON");
    let messages = value["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 4, "all concurrent messages must survive: {listed}");
    for index in 0..4 {
        let body = format!("Concurrent message {index}");
        assert!(
            messages.iter().any(|message| message["body"] == body.as_str()),
            "missing concurrent message {body}: {listed}"
        );
    }
}

// Git Flow preserves branch-targeted message notes across its own branch
// operations: rename retargets the recorded branch, rebase maps notes to
// rewritten commits, and finish moves pending messages to the parent branch for
// merge, rebase, and squash strategies so the work remains discoverable.
#[test]
fn messages_follow_branches_through_rename_rebase_and_finish() {
    let renamed = repository();
    initialize(renamed.path());
    ok(&git_flow(renamed.path(), &["feature", "start", "old", "--no-fetch", "--no-note"]));
    commit(renamed.path(), "rename.txt", "rename\n", "feat: rename work");
    ok(&git_flow(renamed.path(), &["messages", "send", "--branch", "feature/old", "Keep across rename"]));
    ok(&git_flow(renamed.path(), &["feature", "rename", "old", "new"]));
    let renamed_list = ok(&git_flow(renamed.path(), &["messages", "list", "--branch", "feature/new"]));
    assert!(renamed_list.contains("Keep across rename"), "renamed branch list: {renamed_list}");
    let rename_note = note_text(renamed.path(), LOCAL_REF, &rev(renamed.path(), "feature/new"));
    assert!(rename_note.contains("feature/new"), "recorded branch should update: {rename_note}");

    let rebased = repository();
    initialize(rebased.path());
    ok(&git_flow(rebased.path(), &["feature", "start", "topic", "--no-fetch", "--no-note"]));
    commit(rebased.path(), "topic.txt", "topic\n", "feat(topic): work");
    ok(&git_flow(rebased.path(), &["messages", "send", "--branch", "feature/topic", "Keep across rebase"]));
    let old_tip = rev(rebased.path(), "HEAD");
    git(rebased.path(), &["checkout", "-q", "develop"]);
    git(rebased.path(), &["commit", "--allow-empty", "-m", "advance develop"]);
    git(rebased.path(), &["checkout", "-q", "feature/topic"]);
    ok(&git_flow(rebased.path(), &["feature", "update", "topic", "--rebase"]));
    let new_tip = rev(rebased.path(), "HEAD");
    assert_ne!(new_tip, old_tip, "rebase should rewrite the topic commit");
    let rebased_list = ok(&git_flow(rebased.path(), &["messages", "list"]));
    assert!(rebased_list.contains("Keep across rebase"), "rebased branch list: {rebased_list}");
    let new_note = note_text(rebased.path(), LOCAL_REF, &new_tip);
    assert!(new_note.contains("Keep across rebase"), "note should follow rewritten commit: {new_note}");

    for (index, strategy) in ["", "--rebase", "--squash"].into_iter().enumerate() {
        let directory = repository();
        initialize(directory.path());
        ok(&git_flow(directory.path(), &["feature", "start", "done", "--no-fetch", "--no-note"]));
        commit(directory.path(), "done.txt", &format!("done {index}\n"), "feat(done): work");
        ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/done", "Review integration"]));
        let mut args = vec!["feature", "finish", "done", "--no-fetch"];
        if !strategy.is_empty() {
            args.push(strategy);
        }
        let finished = ok(&git_flow(directory.path(), &args));
        assert!(finished.contains("1 pending message for branch 'develop'"), "{strategy}: finish notice: {finished}");
        let develop_list = ok(&git_flow(directory.path(), &["messages", "list", "--branch", "develop"]));
        assert!(develop_list.contains("Review integration"), "{strategy}: develop list: {develop_list}");
        let recall = ok(&git_flow(directory.path(), &["recall", "--format", "json", "--max-bytes", "0"]));
        let recall_value: serde_json::Value = serde_json::from_str(&recall).expect("recall JSON");
        assert!(
            recall_value["messages"]
                .as_array()
                .expect("messages")
                .iter()
                .any(|message| message["body"] == "Review integration" && message["branch"] == "develop"),
            "{strategy}: finished message should surface on develop: {recall}"
        );
    }
}
