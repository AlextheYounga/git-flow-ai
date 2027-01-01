use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::support::{git, git_flow, initialize, repository, repository_with_remote};

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

fn refs(directory: &Path, prefix: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["for-each-ref", "--format=%(refname)", prefix]).stdout).trim().to_owned()
}

fn git_attempt(directory: &Path, args: &[&str]) -> Output {
    Command::new("git").args(args).current_dir(directory).output().expect("run git command")
}

fn commit(directory: &Path, file: &str, contents: &str, message: &str) {
    fs::write(directory.join(file), contents).expect("write committed file");
    git(directory, &["add", file]);
    git(directory, &["commit", "-m", message]);
}

fn clone_from(remote: &Path, email: &str) -> (tempfile::TempDir, PathBuf) {
    let parent = tempfile::tempdir().expect("create clone parent");
    let clone = parent.path().join("clone");
    git(parent.path(), &["clone", remote.to_str().expect("UTF-8 remote"), clone.to_str().expect("UTF-8 clone")]);
    git(&clone, &["config", "user.name", "Clone User"]);
    git(&clone, &["config", "user.email", email]);
    let initialized = git_flow(&clone, &["init", "--defaults", "--no-skills"]);
    assert!(initialized.status.success(), "clone init failed: {}", text(&initialized));
    (parent, clone)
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

fn shared_branch_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let (alice, remote) = repository_with_remote("origin");
    git(alice.path(), &["config", "user.email", "alice@example.org"]);
    ok(&git_flow(alice.path(), &["feature", "start", "checkout", "--no-fetch", "--no-note"]));
    commit(alice.path(), "checkout.txt", "checkout\n", "feat(checkout): work");
    git(alice.path(), &["push", "origin", "feature/checkout"]);
    git(alice.path(), &["checkout", "-q", "develop"]);
    ok(&git_flow(alice.path(), &["feature", "start", "alice", "--no-fetch", "--no-note"]));
    commit(alice.path(), "alice.txt", "alice\n", "feat(alice): work");
    git(alice.path(), &["push", "origin", "feature/alice"]);
    (alice, remote)
}

// Internal messages stay in a local notes ref and never ride along with external
// publication. External messages are selected into their own notes ref, pushed
// only by an explicit command, and require an explicit pull before another clone
// can see them. External replies and acknowledgements share that explicit step.
#[test]
fn external_messages_publish_and_pull_only_the_external_notes_ref() {
    let (alice, remote) = shared_branch_remote();
    let (bob_parent, bob) = clone_from(remote.path(), "bob@example.org");
    let checkout = git(&bob, &["checkout", "-q", "-b", "feature/checkout", "--track", "origin/feature/checkout"]);
    assert!(checkout.status.success(), "checkout failed: {}", text(&checkout));

    ok(&git_flow(alice.path(), &["messages", "send", "--branch", "feature/checkout", "Internal only"]));
    let sent = ok(&git_flow(
        alice.path(),
        &["messages", "send", "--external", "--branch", "feature/checkout", "External contract ready"],
    ));
    assert!(sent.contains("refs/notes/messages/external"), "external send output: {sent}");
    assert!(!refs(alice.path(), "refs/notes/messages/local").is_empty());
    assert!(!refs(alice.path(), "refs/notes/messages/external").is_empty());
    assert!(refs(remote.path(), "refs/notes").is_empty(), "sending must not publish anything");

    assert!(ok(&git_flow(&bob, &["messages", "list"])).contains("No pending messages for branch 'feature/checkout'"));
    let fetched = git(&bob, &["fetch", "origin"]);
    assert!(fetched.status.success(), "ordinary fetch failed: {}", text(&fetched));
    assert!(refs(&bob, "refs/notes/messages").is_empty(), "ordinary branch fetch must not fetch message notes");

    ok(&git_flow(alice.path(), &["messages", "push"]));
    assert!(!refs(remote.path(), "refs/notes/messages/external").is_empty());
    assert!(refs(remote.path(), "refs/notes/messages/local").is_empty(), "local notes must never be pushed");
    assert!(refs(remote.path(), "refs/heads/git-flow/messages").is_empty());

    let pulled = ok(&git_flow(&bob, &["messages", "pull"]));
    assert!(pulled.contains("Pulled external message notes"), "pull output: {pulled}");
    assert!(!refs(&bob, "refs/notes/messages/external").is_empty());
    assert!(refs(&bob, "refs/notes/messages/local").is_empty(), "local notes stay local to Alice's clone");
    let bob_list = ok(&git_flow(&bob, &["messages", "list"]));
    assert!(bob_list.contains("External contract ready"), "external message visible after pull: {bob_list}");
    assert!(!bob_list.contains("Internal only"), "internal message must not be visible after pull: {bob_list}");
    let bob_recall = ok(&git_flow(&bob, &["recall", "--format", "json", "--max-bytes", "0"]));
    let bob_recall_value: serde_json::Value = serde_json::from_str(&bob_recall).expect("recall JSON");
    assert_eq!(bob_recall_value["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(bob_recall_value["messages"][0]["external"], true);
    assert_eq!(bob_recall_value["messages"][0]["body"], "External contract ready");

    let external_id = message_id(&bob, "feature/checkout", "External contract ready");
    ok(&git_flow(&bob, &["messages", "reply", &external_id, "Will integrate the contract"]));
    let reply_note = String::from_utf8_lossy(
        &git(&bob, &["notes", "--ref=refs/notes/messages/external", "show", "origin/feature/alice"]).stdout,
    )
    .into_owned();
    assert!(reply_note.contains("Will integrate the contract"), "reply attaches to sender branch commit: {reply_note}");
    assert!(reply_note.contains("feature/alice"), "reply targets sender branch: {reply_note}");
    let bob_after_reply = ok(&git_flow(&bob, &["messages", "list"]));
    assert!(bob_after_reply.contains("No pending messages"), "reply acknowledges original: {bob_after_reply}");
    ok(&git_flow(&bob, &["messages", "push"]));
    ok(&git_flow(alice.path(), &["messages", "pull"]));
    let alice_list = ok(&git_flow(alice.path(), &["messages", "list"]));
    assert!(alice_list.contains("Will integrate the contract"), "reply visible to sender: {alice_list}");
    let alice_original =
        ok(&git_flow(alice.path(), &["messages", "list", "--branch", "feature/checkout", "--all", "--json"]));
    let alice_original_value: serde_json::Value = serde_json::from_str(&alice_original).expect("all list JSON");
    let external_entry = alice_original_value["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|message| message["body"] == "External contract ready")
        .expect("external message");
    assert_eq!(external_entry["handled"]["action"], "replied");
    assert_eq!(external_entry["handled"]["by"], "bob@example.org");
    let alice_checkout_pending = ok(&git_flow(alice.path(), &["messages", "list", "--branch", "feature/checkout"]));
    assert!(alice_checkout_pending.contains("Internal only"), "local message remains local: {alice_checkout_pending}");
    assert!(!alice_checkout_pending.contains("External contract ready"), "replied external message is handled");
    let _ = bob_parent;
}

// Independent external updates in separate clones may diverge. Synchronization
// merges note records without force-pushing, keeps every message and handling
// record, and never resurrects a deleted message after concurrent updates.
#[test]
fn concurrent_external_updates_merge_without_losing_or_resurrecting_messages() {
    let (alice, remote) = shared_branch_remote();
    let (bob_parent, bob) = clone_from(remote.path(), "bob@example.org");
    let checkout = git(&bob, &["checkout", "-q", "-b", "feature/checkout", "--track", "origin/feature/checkout"]);
    assert!(checkout.status.success(), "checkout failed: {}", text(&checkout));
    let alice_checkout = git(alice.path(), &["checkout", "-q", "feature/checkout"]);
    assert!(alice_checkout.status.success(), "alice checkout failed: {}", text(&alice_checkout));
    git(alice.path(), &["config", "user.email", "alice@example.org"]);

    ok(&git_flow(alice.path(), &["messages", "send", "--external", "--branch", "feature/checkout", "From Alice"]));
    ok(&git_flow(&bob, &["messages", "send", "--external", "--branch", "feature/checkout", "From Bob"]));
    ok(&git_flow(alice.path(), &["messages", "push"]));
    let rejected = git_flow(&bob, &["messages", "push"]);
    assert!(!rejected.status.success(), "diverged push must be rejected: {}", text(&rejected));
    let synced = ok(&git_flow(&bob, &["messages", "sync"]));
    assert!(synced.contains("Synced external message notes"), "sync output: {synced}");
    ok(&git_flow(alice.path(), &["messages", "pull"]));
    let alice_list = ok(&git_flow(alice.path(), &["messages", "list"]));
    assert!(alice_list.contains("From Alice") && alice_list.contains("From Bob"), "alice list: {alice_list}");

    let alice_id = message_id(alice.path(), "feature/checkout", "From Alice");
    ok(&git_flow(alice.path(), &["messages", "delete", &alice_id]));
    ok(&git_flow(&bob, &["messages", "send", "--external", "--branch", "feature/checkout", "From Bob again"]));
    ok(&git_flow(alice.path(), &["messages", "push"]));
    let rejected_again = git_flow(&bob, &["messages", "push"]);
    assert!(!rejected_again.status.success(), "concurrent update push must be rejected: {}", text(&rejected_again));
    ok(&git_flow(&bob, &["messages", "sync"]));
    ok(&git_flow(alice.path(), &["messages", "pull"]));

    for directory in [alice.path(), bob.as_path()] {
        let pending = ok(&git_flow(directory, &["messages", "list", "--branch", "feature/checkout"]));
        assert!(!pending.contains("From Alice\n"), "deleted message must not be resurrected: {pending}");
        assert!(pending.contains("From Bob"), "Bob's message must survive merge: {pending}");
        assert!(pending.contains("From Bob again"), "concurrent message must survive merge: {pending}");
        let all = ok(&git_flow(directory, &["messages", "list", "--branch", "feature/checkout", "--all", "--json"]));
        let value: serde_json::Value = serde_json::from_str(&all).expect("all list JSON");
        let deleted = value["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .find(|message| message["body"] == "From Alice")
            .expect("deleted message record");
        assert_eq!(deleted["handled"]["action"], "deleted", "handling record must survive merge");
    }
    let _ = bob_parent;
}

// The init-installed pre-push hook refuses accidental publication of the local
// messages ref, including mirror pushes, while external publication remains
// deliberate and local messages stay available.
#[test]
fn local_messages_stay_local_and_pre_push_guard_blocks_local_ref_and_mirror() {
    let (directory, remote) = repository_with_remote("origin");
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    ok(&git_flow(directory.path(), &["feature", "start", "checkout", "--no-fetch", "--no-note"]));
    commit(directory.path(), "checkout.txt", "checkout\n", "feat(checkout): work");
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/checkout", "Keep local"]));
    let pushed = ok(&git_flow(directory.path(), &["messages", "push"]));
    assert!(pushed.contains("No local external message notes"), "push output: {pushed}");
    assert!(refs(remote.path(), "refs/notes").is_empty());

    let direct = git_attempt(directory.path(), &["push", "origin", "refs/notes/messages/local"]);
    assert!(!direct.status.success(), "direct push of local messages ref must be refused: {}", text(&direct));
    assert!(
        text(&direct).contains("refusing to push local coordination messages ref"),
        "guard message: {}",
        text(&direct)
    );
    assert!(refs(remote.path(), "refs/notes/messages/local").is_empty());
    let mirror = git_attempt(directory.path(), &["push", "--mirror", "origin"]);
    assert!(!mirror.status.success(), "mirror push must be refused by the guard: {}", text(&mirror));
    assert!(refs(remote.path(), "refs/notes/messages/local").is_empty());
    assert!(refs(remote.path(), "refs/heads/git-flow/messages").is_empty());
    let local_list = ok(&git_flow(directory.path(), &["messages", "list"]));
    assert!(local_list.contains("Keep local"), "local message must remain readable: {local_list}");

    git(directory.path(), &["notes", "--ref=refs/notes/commits", "add", "-m", "project context", "develop"]);
    ok(&git_flow(directory.path(), &["notes", "push"]));
    let remote_notes = refs(remote.path(), "refs/notes");
    assert!(remote_notes.contains("refs/notes/commits"), "project notes push should work: {remote_notes}");
    assert!(
        !remote_notes.contains("refs/notes/messages"),
        "notes synchronization must not transfer message refs: {remote_notes}"
    );
}

// An existing repository pre-push hook is preserved as a backup and chained
// ahead of git-flow's local message guard when init installs its hooks. It
// receives Git's arguments and stdin, keeps stdout/stderr, and runs before the
// guard so an ordinary push succeeds while a local-messages push is still
// refused.
#[cfg(unix)]
#[test]
fn init_chains_existing_pre_push_hook() {
    use std::os::unix::fs::PermissionsExt;

    let directory = repository();
    let hooks = directory.path().join(".git/hooks");
    fs::create_dir_all(&hooks).expect("create hooks directory");
    let existing = hooks.join("pre-push");
    fs::write(
        &existing,
        "#!/bin/sh\n\
         printf 'original-pre-push-out\\n'\n\
         printf 'original-pre-push-err\\n' >&2\n\
         printf '%s\\n' \"$@\" > \"$(git rev-parse --show-toplevel)/pre-push-args\"\n\
         cat > \"$(git rev-parse --show-toplevel)/pre-push-stdin\"\n\
         echo original-pre-push > \"$(git rev-parse --show-toplevel)/pre-push-ran\"\n",
    )
    .expect("write existing pre-push hook");
    let mut permissions = fs::metadata(&existing).expect("inspect existing hook").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&existing, permissions).expect("make existing hook executable");
    initialize(directory.path());
    assert!(hooks.join("pre-push.pre-git-flow").is_file(), "existing hook was not preserved");
    let script = fs::read_to_string(&existing).expect("read installed pre-push hook");
    assert!(script.contains("# git-flow authorship hook"), "managed marker missing: {script}");
    assert!(script.contains("hook pre-push"), "hook entrypoint missing: {script}");
    git(directory.path(), &["config", "user.email", "alice@example.org"]);
    ok(&git_flow(directory.path(), &["feature", "start", "checkout", "--no-fetch", "--no-note"]));
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/checkout", "Keep local"]));
    let remote = tempfile::tempdir().expect("create remote parent");
    let bare = remote.path().join("origin.git");
    let bare_path = bare.to_str().expect("UTF-8 remote");
    git(remote.path(), &["init", "--bare", "--initial-branch=main", bare_path]);
    git(directory.path(), &["remote", "add", "origin", bare_path]);
    git(directory.path(), &["config", "user.email", "alice@example.org"]);

    let ordinary = git_attempt(directory.path(), &["push", "origin", "feature/checkout"]);
    let ordinary_output = text(&ordinary);
    assert!(ordinary.status.success(), "ordinary push should succeed: {ordinary_output}");
    assert!(ordinary_output.contains("original-pre-push-out"), "stdout missing: {ordinary_output}");
    assert!(ordinary_output.contains("original-pre-push-err"), "stderr missing: {ordinary_output}");
    let args = fs::read_to_string(directory.path().join("pre-push-args")).expect("read pre-push args");
    let args: Vec<&str> = args.lines().collect();
    assert_eq!(args, vec!["origin", bare_path], "pre-push arguments changed");
    let stdin = fs::read_to_string(directory.path().join("pre-push-stdin")).expect("read pre-push stdin");
    assert!(stdin.contains("refs/heads/feature/checkout"), "pre-push stdin missing refs: {stdin}");

    let push = git_attempt(directory.path(), &["push", "--mirror", "origin"]);
    let mirror_output = text(&push);
    assert!(!push.status.success(), "guard must still run after chained hook: {mirror_output}");
    assert!(
        mirror_output.contains("refusing to push local coordination messages ref"),
        "guard error missing: {mirror_output}"
    );
    let original_at = mirror_output.find("original-pre-push-out").expect("original hook output");
    let guard_at = mirror_output.find("refusing to push local coordination messages ref").expect("guard output");
    assert!(original_at < guard_at, "original pre-push hook must run before the guard: {mirror_output}");
    assert!(directory.path().join("pre-push-ran").is_file(), "original pre-push hook should run first");
}

// A preserved pre-push hook's failure must return its exact exit status, keep
// its output, and prevent git-flow's guard from running, so existing hook policy
// keeps authority over pushes while a normal guard failure still blocks.
#[cfg(unix)]
#[test]
fn pre_push_original_failure_preserves_status_and_skips_guard() {
    use std::{io::Write, os::unix::fs::PermissionsExt, process::Stdio};

    let directory = repository();
    let hooks = directory.path().join(".git/hooks");
    fs::create_dir_all(&hooks).expect("create hooks directory");
    let existing = hooks.join("pre-push");
    fs::write(
        &existing,
        "#!/bin/sh\nprintf 'original-pre-push-failed\\n'\nprintf 'original-pre-push-failed-err\\n' >&2\nexit 7\n",
    )
    .expect("write existing pre-push hook");
    let mut permissions = fs::metadata(&existing).expect("inspect existing hook").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&existing, permissions).expect("make existing hook executable");
    initialize(directory.path());

    let mut child = Command::new(&existing)
        .args(["origin", "unused"])
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run installed pre-push hook");
    child
        .stdin
        .take()
        .expect("open hook stdin")
        .write_all(b"refs/notes/messages/local a refs/notes/messages/local b\n")
        .expect("write hook stdin");
    let output = child.wait_with_output().expect("wait for installed pre-push hook");
    let output_text = text(&output);
    assert_eq!(output.status.code(), Some(7), "original hook status was not preserved: {output_text}");
    assert!(output_text.contains("original-pre-push-failed"), "stdout missing: {output_text}");
    assert!(output_text.contains("original-pre-push-failed-err"), "stderr missing: {output_text}");
    assert!(
        !output_text.contains("refusing to push local coordination messages ref"),
        "guard must not run after a failing original hook: {output_text}"
    );
}
