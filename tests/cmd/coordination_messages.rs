use std::fs;
use std::path::Path;
use std::process::Output;

use super::support::{git, git_flow, git_flow_with_input, initialize, repository};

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

// Messages live on a separate empty-commit trunk, leave the caller's worktree
// and branch untouched, form explicit threads through In-Reply-To, and stay
// pending until the recipient resolves them. Showing a message must not alter
// the trunk or mark it read.
#[test]
fn message_trunk_threads_and_per_user_resolution() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    fs::write(directory.path().join("wip.txt"), "untracked\n").expect("write worktree file");
    let head_before = rev(directory.path(), "HEAD");
    let develop_before = rev(directory.path(), "develop");

    let sent = ok(&git_flow_with_input(
        directory.path(),
        &["messages", "send", "--to", "bob@example.org", "-"],
        "Line one\n\nTo: not-metadata\n--git-flow-meta--\nLine two",
    ));
    assert!(sent.contains("Sent message"), "send output: {sent}");
    assert_eq!(rev(directory.path(), "HEAD"), head_before, "sending must not move HEAD");
    assert_eq!(rev(directory.path(), "develop"), develop_before, "sending must not move develop");
    assert_eq!(String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout).trim(), "develop");
    assert!(String::from_utf8_lossy(&git(directory.path(), &["status", "--porcelain"]).stdout).contains("?? wip.txt"));
    let message_id = rev(directory.path(), "git-flow/messages");
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["ls-tree", "--name-only", &message_id]).stdout)
            .trim()
            .is_empty(),
        "message commit must have an empty tree"
    );
    let raw = String::from_utf8_lossy(&git(directory.path(), &["cat-file", "commit", &message_id]).stdout).into_owned();
    assert!(raw.contains("Line one\n\nTo: not-metadata\n--git-flow-meta--\nLine two"));
    assert!(raw.contains("\nFrom: alice@example.org\n"));
    assert!(raw.contains("\nTo: bob@example.org\n"));
    assert!(raw.contains("\nKind: message\n"));

    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    let first_inbox = ok(&git_flow(directory.path(), &["messages", "inbox"]));
    assert!(first_inbox.contains("Message"), "inbox output: {first_inbox}");
    assert!(first_inbox.contains("from alice@example.org to bob@example.org"));
    assert!(first_inbox.contains("Line two"));
    assert_eq!(rev(directory.path(), "git-flow/messages"), message_id, "inbox must not mark mail read");
    let second_inbox = ok(&git_flow(directory.path(), &["messages", "inbox"]));
    assert!(second_inbox.contains("Line two"), "unresolved message must remain after repeated inbox");

    let replied = ok(&git_flow(directory.path(), &["messages", "reply", &message_id[..7], "Thanks, checking."]));
    assert!(replied.contains("to alice@example.org"), "reply output: {replied}");
    let reply_id = rev(directory.path(), "git-flow/messages");
    assert_ne!(reply_id, message_id);
    let reply_raw =
        String::from_utf8_lossy(&git(directory.path(), &["cat-file", "commit", &reply_id]).stdout).into_owned();
    assert!(reply_raw.contains(&format!("In-Reply-To: {message_id}")));
    assert!(reply_raw.contains("\nKind: reply\n"));
    assert!(reply_raw.contains("\nFrom: bob@example.org\n"));
    assert!(reply_raw.contains("\nTo: alice@example.org\n"));

    let bob_after_reply = ok(&git_flow(directory.path(), &["messages", "inbox"]));
    assert!(bob_after_reply.contains("Line two"), "a reply must not implicitly resolve the original");
    let thread = ok(&git_flow(directory.path(), &["messages", "inbox", "--thread"]));
    assert!(thread.contains("Thread"), "thread output: {thread}");
    assert!(thread.contains("Thanks, checking."));
    assert!(thread.contains("Line one"));

    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    let wrong_user = git_flow(directory.path(), &["messages", "resolve", &message_id[..7]]);
    assert!(!wrong_user.status.success(), "only the recipient may resolve a message");
    assert!(text(&wrong_user).contains("addressed to bob@example.org"));
    assert_eq!(rev(directory.path(), "git-flow/messages"), reply_id, "failed resolution must not move trunk");

    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    let resolved = ok(&git_flow(directory.path(), &["messages", "resolve", &message_id[..7]]));
    assert!(resolved.contains("Resolved message"));
    let resolution_id = rev(directory.path(), "git-flow/messages");
    let resolution_raw =
        String::from_utf8_lossy(&git(directory.path(), &["cat-file", "commit", &resolution_id]).stdout).into_owned();
    assert!(resolution_raw.contains(&format!("Resolves: {message_id}")));
    assert!(resolution_raw.contains("\nTo: bob@example.org\n"));
    assert!(
        ok(&git_flow(directory.path(), &["messages", "inbox"])).contains("No unresolved messages for bob@example.org")
    );
    let already = ok(&git_flow(directory.path(), &["messages", "resolve", &message_id[..7]]));
    assert!(already.contains("already resolved"));
    assert_eq!(rev(directory.path(), "git-flow/messages"), resolution_id, "duplicate resolution must be a no-op");

    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    let alice_inbox = ok(&git_flow(directory.path(), &["messages", "inbox"]));
    assert!(alice_inbox.contains("Thanks, checking."), "reply addressed to alice must remain unresolved for her");

    let recall = ok(&git_flow(
        directory.path(),
        &["recall", "--search", "not-metadata", "--format", "json", "--max-bytes", "0"],
    ));
    let recall_value: serde_json::Value = serde_json::from_str(&recall).expect("recall JSON");
    assert_eq!(
        recall_value["commits"].as_array().map(Vec::len),
        Some(0),
        "ordinary project recall must not search the message trunk"
    );
    let explicit = ok(&git_flow(
        directory.path(),
        &["recall", "--commit", &message_id, "--full", "--format", "json", "--max-bytes", "0"],
    ));
    let explicit_value: serde_json::Value = serde_json::from_str(&explicit).expect("explicit commit recall JSON");
    assert_eq!(explicit_value["commits"].as_array().map(Vec::len), Some(1));
}

// A coordinator often needs to see whether an agent that already finished has
// received a late reply. Inspecting another identity's inbox must reveal its
// unresolved messages without changing the caller's identity, resolving
// anything on its behalf, or moving the message trunk.
#[test]
fn inbox_can_inspect_another_identity_read_only() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    ok(&git_flow(directory.path(), &["messages", "send", "--to", "bob@example.org", "Late reply for Bob"]));
    let trunk_before = rev(directory.path(), "git-flow/messages");

    git(directory.path(), &["config", "user.email", "carol@example.org"]);
    let inspected = ok(&git_flow(directory.path(), &["messages", "inbox", "--identity", "bob@example.org"]));
    assert!(inspected.contains("Unresolved messages for bob@example.org"), "inspected inbox: {inspected}");
    assert!(inspected.contains("Late reply for Bob"), "inspected inbox body: {inspected}");
    let json_output =
        ok(&git_flow(directory.path(), &["messages", "inbox", "--identity", "bob@example.org", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&json_output).expect("inbox JSON");
    assert_eq!(value["identity"], "bob@example.org");
    assert_eq!(value["messages"][0]["body"], "Late reply for Bob");

    let own = ok(&git_flow(directory.path(), &["messages", "inbox"]));
    assert!(own.contains("No unresolved messages for carol@example.org"), "caller inbox changed: {own}");
    assert_eq!(rev(directory.path(), "git-flow/messages"), trunk_before, "inspection must not resolve or send");
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["config", "--get", "user.email"]).stdout).trim(),
        "carol@example.org",
        "inspection must not change the configured identity"
    );
    let invalid = git_flow(directory.path(), &["messages", "inbox", "--identity", "bad\nidentity"]);
    assert!(!invalid.status.success(), "control characters in an inspected identity must fail: {}", text(&invalid));
}

// Reply recipients can be overridden, JSON inbox output exposes structured
// fields for agents, and unknown or empty message targets fail without changing
// the message trunk.
#[test]
fn reply_override_json_inbox_and_invalid_targets() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    ok(&git_flow(directory.path(), &["messages", "send", "--to", "bob@example.org", "Original note"]));
    let message_id = rev(directory.path(), "git-flow/messages");

    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    ok(&git_flow(directory.path(), &["messages", "reply", "--to", "carol@example.org", &message_id[..7], "For Carol"]));
    let reply_id = rev(directory.path(), "git-flow/messages");

    git(directory.path(), &["config", "user.email", "carol@example.org"]);
    let json = ok(&git_flow(directory.path(), &["messages", "inbox", "--thread", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&json).expect("inbox JSON");
    assert_eq!(value["identity"], "carol@example.org");
    assert_eq!(value["messages"][0]["body"], "For Carol");
    assert_eq!(value["messages"][0]["from"], "bob@example.org");
    assert_eq!(value["messages"][0]["in_reply_to"], message_id);
    assert_eq!(value["threads"][0].as_array().map(Vec::len), Some(2));

    let missing = git_flow(directory.path(), &["messages", "reply", "deadbeef", "nope"]);
    assert!(!missing.status.success());
    assert!(text(&missing).contains("not found"));
    let empty = git_flow(directory.path(), &["messages", "send", "--to", "bob@example.org", ""]);
    assert!(!empty.status.success());
    assert!(text(&empty).contains("cannot be empty"));
    assert_eq!(rev(directory.path(), "git-flow/messages"), reply_id, "failed sends must not move the trunk");
}
