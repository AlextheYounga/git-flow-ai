use std::path::{Path, PathBuf};
use std::process::Output;

use super::support::{git, git_flow, initialize, repository, repository_with_remote};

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

fn refs(directory: &Path, prefix: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["for-each-ref", "--format=%(refname)", prefix]).stdout).trim().to_owned()
}

fn clone_from(source: &Path, remote: &Path) -> (tempfile::TempDir, PathBuf) {
    let parent = tempfile::tempdir().expect("create clone parent");
    let clone = parent.path().join("clone");
    git(source, &["clone", remote.to_str().expect("remote path"), clone.to_str().expect("clone path")]);
    let initialized = git_flow(&clone, &["init", "--defaults", "--no-skills"]);
    assert!(initialized.status.success(), "clone init failed: {}", text(&initialized));
    git(&clone, &["config", "user.name", "Clone User"]);
    (parent, clone)
}

// Synchronization is explicit and transfers only the message trunk. A future
// clone can receive a waiting message, reply, and synchronize back without
// live sessions or notes refs being involved.
#[test]
fn explicit_sync_carries_message_trunk_between_clones() {
    let (alice, remote) = repository_with_remote("origin");
    git(alice.path(), &["config", "user.email", "alice@example.org"]);
    let (bob_parent, bob) = clone_from(alice.path(), remote.path());
    git(&bob, &["config", "user.email", "bob@example.org"]);
    let _bob_parent = bob_parent;

    ok(&git_flow(alice.path(), &["messages", "send", "--to", "bob@example.org", "Hello from Alice"]));
    let message_id = rev(alice.path(), "git-flow/messages");
    assert!(refs(remote.path(), "refs/heads/git-flow/messages").is_empty());
    assert!(refs(remote.path(), "refs/notes").is_empty());

    let pushed = ok(&git_flow(alice.path(), &["messages", "sync"]));
    assert!(pushed.contains("Pushed message trunk"), "push output: {pushed}");
    assert_eq!(rev(remote.path(), "refs/heads/git-flow/messages"), message_id);
    assert!(refs(remote.path(), "refs/notes").is_empty(), "message sync must not create or transfer notes refs");

    let pulled = ok(&git_flow(&bob, &["messages", "sync"]));
    assert!(pulled.contains("Pulled message trunk"), "pull output: {pulled}");
    assert_eq!(rev(&bob, "git-flow/messages"), message_id);
    let inbox = ok(&git_flow(&bob, &["messages", "inbox"]));
    assert!(inbox.contains("Hello from Alice"), "recipient inbox: {inbox}");

    ok(&git_flow(&bob, &["messages", "reply", &message_id[..7], "Reply from Bob"]));
    let reply_id = rev(&bob, "git-flow/messages");
    ok(&git_flow(&bob, &["messages", "sync"]));
    ok(&git_flow(alice.path(), &["messages", "sync"]));
    assert_eq!(rev(alice.path(), "git-flow/messages"), reply_id);
    let alice_inbox = ok(&git_flow(alice.path(), &["messages", "inbox"]));
    assert!(alice_inbox.contains("Reply from Bob"), "sender inbox after sync: {alice_inbox}");
}

// Independent sends in two clones produce divergent message histories.
// Synchronization merges both histories without force-pushing, preserves both
// message commits, and leaves every participant able to read the combined trunk.
#[test]
fn concurrent_sends_merge_both_message_histories() {
    let (alice, remote) = repository_with_remote("origin");
    git(alice.path(), &["config", "user.email", "alice@example.org"]);
    let (bob_parent, bob) = clone_from(alice.path(), remote.path());
    git(&bob, &["config", "user.email", "bob@example.org"]);
    let _bob_parent = bob_parent;

    ok(&git_flow(alice.path(), &["messages", "send", "--to", "bob@example.org", "From Alice"]));
    ok(&git_flow(&bob, &["messages", "send", "--to", "alice@example.org", "From Bob"]));
    let alice_message = rev(alice.path(), "git-flow/messages");
    let bob_message = rev(&bob, "git-flow/messages");
    assert_ne!(alice_message, bob_message);

    ok(&git_flow(alice.path(), &["messages", "sync"]));
    let merged = ok(&git_flow(&bob, &["messages", "sync"]));
    assert!(merged.contains("Merged concurrent message histories"), "merge output: {merged}");
    let merge_tip = rev(&bob, "git-flow/messages");
    let ancestry = String::from_utf8_lossy(&git(&bob, &["rev-list", "git-flow/messages"]).stdout).into_owned();
    assert!(ancestry.lines().any(|line| line == alice_message), "Alice's message must survive merge");
    assert!(ancestry.lines().any(|line| line == bob_message), "Bob's message must survive merge");
    assert_eq!(
        String::from_utf8_lossy(&git(&bob, &["rev-list", "--parents", "-n", "1", &merge_tip]).stdout)
            .split_whitespace()
            .count(),
        3,
        "divergent histories must be joined by a two-parent merge commit"
    );
    assert_eq!(rev(remote.path(), "refs/heads/git-flow/messages"), merge_tip);

    ok(&git_flow(alice.path(), &["messages", "sync"]));
    assert_eq!(rev(alice.path(), "git-flow/messages"), merge_tip);
    let alice_inbox = ok(&git_flow(alice.path(), &["messages", "inbox"]));
    assert!(alice_inbox.contains("From Bob"));
    let bob_inbox = ok(&git_flow(&bob, &["messages", "inbox"]));
    assert!(bob_inbox.contains("From Alice"));
}

// A failed or unavailable remote must not lose or rewrite local messages.
#[test]
fn failed_sync_keeps_local_messages() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    git(directory.path(), &["remote", "add", "origin", "missing-message-remote"]);
    ok(&git_flow(directory.path(), &["messages", "send", "--to", "bob@example.org", "Keep me locally"]));
    let message_id = rev(directory.path(), "git-flow/messages");

    let failed = git_flow(directory.path(), &["messages", "sync"]);
    assert!(!failed.status.success(), "sync against a missing remote should fail");
    assert_eq!(rev(directory.path(), "git-flow/messages"), message_id);
    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    let inbox = ok(&git_flow(directory.path(), &["messages", "inbox"]));
    assert!(inbox.contains("Keep me locally"));
}
