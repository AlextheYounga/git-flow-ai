use std::fs;
use std::process::Output;

use super::integrate_support::{commit_on, merge_state_path, output_text};
use super::support::{allow_unsafe_merge, git, git_flow, initialize, repository, repository_with_remote};

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

fn participant_id(output: &str) -> String {
    let start = output.find('\'').expect("participant id quote");
    let rest = &output[start + 1..];
    let end = rest.find('\'').expect("closing participant id quote");
    rest[..end].to_owned()
}

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).expect("valid JSON output")
}

// Registrations are local clone metadata shared by every linked worktree and
// the main checkout. They identify participants independently of worktrees,
// support several reported locations for one participant, and keep reported
// intent separate from observed Git worktree facts.
#[test]
fn registrations_are_local_to_clone_and_list_observed_worktrees() {
    let directory = repository();
    initialize(directory.path());
    let main_id = participant_id(&ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "Main agent", "--task", "Main work"],
    )));
    let started =
        ok(&git_flow(directory.path(), &["feature", "start", "topic", "--worktree", "--no-fetch", "--no-note"]));
    assert!(started.contains("Created worktree"), "start output: {started}");
    let worktree = directory.path().join(".worktrees/feature/topic");
    let worktree_id = participant_id(&ok(&git_flow(
        &worktree,
        &["agents", "register", "--name", "Topic agent", "--task", "Topic work"],
    )));
    assert_ne!(main_id, worktree_id);

    let from_worktree = ok(&git_flow(&worktree, &["agents", "list"]));
    assert!(from_worktree.contains("Main work"), "linked worktrees must see clone-local registrations");
    assert!(from_worktree.contains("Topic work"));

    ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--id",
            &worktree_id,
            "--task",
            "Topic work updated",
            "--location",
            directory.path().to_str().expect("main path"),
            "--location",
            worktree.to_str().expect("worktree path"),
            "--session",
            "ses-123",
        ],
    ));
    fs::write(worktree.join("changed.txt"), "changed\n").expect("write worktree change");
    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let value = json(&listed);
    assert_eq!(value["participants"].as_array().map(Vec::len), Some(2));
    let participants = value["participants"].as_array().expect("participants array");
    let updated =
        participants.iter().find(|participant| participant["id"] == worktree_id.as_str()).expect("updated participant");
    assert_eq!(updated["task"], "Topic work updated");
    assert_eq!(updated["session_id"], "ses-123");
    assert_eq!(updated["locations"].as_array().map(Vec::len), Some(2));
    let main_participant =
        participants.iter().find(|participant| participant["id"] == main_id.as_str()).expect("main participant");
    assert_eq!(main_participant["locations"].as_array().map(Vec::len), Some(1));
    assert_eq!(main_participant["locations"][0]["branch"], "develop");

    let worktrees = value["worktrees"].as_array().expect("worktrees array");
    assert_eq!(worktrees.len(), 2);
    let main_worktree = worktrees.iter().find(|entry| entry["main"] == true).expect("main worktree");
    assert_eq!(main_worktree["branch"], "develop");
    let linked = worktrees.iter().find(|entry| entry["branch"] == "feature/topic").expect("linked worktree");
    assert_eq!(linked["changed_files"], 1);
    assert_eq!(linked["path"], worktree.to_str().expect("worktree path"));
    assert!(linked["last_commit"].as_str().is_some());

    ok(&git_flow(directory.path(), &["agents", "unregister", &main_id]));
    ok(&git_flow(directory.path(), &["agents", "unregister", &worktree_id]));
    let empty = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(empty.contains("No local participants registered."));
    assert!(empty.contains("Observed worktrees (Git facts)"));
    assert!(empty.contains("main"));
}

// Parallel agents need to discover where to send messages even before they
// register. Observed worktrees therefore report each worktree's effective
// message identity in both `agents list` and `status`, letting a coordinator
// see distinct mailboxes or a shared one without reading Git config files.
#[test]
fn observed_worktrees_report_configured_message_identities() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "extensions.worktreeConfig", "true"]);
    ok(&git_flow(directory.path(), &["feature", "start", "topic", "--worktree", "--no-fetch", "--no-note"]));
    let worktree = directory.path().join(".worktrees/feature/topic");
    git(&worktree, &["config", "--worktree", "gitflow.messages.identity", "topic@example.org"]);

    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let value = json(&listed);
    let worktrees = value["worktrees"].as_array().expect("worktrees array");
    let main = worktrees.iter().find(|entry| entry["main"] == true).expect("main worktree");
    assert_eq!(main["message_identity"], "test@example.com");
    let linked = worktrees.iter().find(|entry| entry["branch"] == "feature/topic").expect("linked worktree");
    assert_eq!(linked["message_identity"], "topic@example.org");

    let human_list = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(
        human_list.contains("message identity: topic@example.org"),
        "list should expose the worktree mailbox: {human_list}"
    );

    let status = ok(&git_flow(directory.path(), &["status", "--json"]));
    let status_value = json(&status);
    let status_worktrees = status_value["worktrees"]["entries"].as_array().expect("status worktrees array");
    let status_linked =
        status_worktrees.iter().find(|entry| entry["branch"] == "feature/topic").expect("status linked worktree");
    assert_eq!(status_linked["message_identity"], "topic@example.org");
    let human_status = ok(&git_flow(directory.path(), &["status"]));
    assert!(
        human_status.contains("message identity: topic@example.org"),
        "status should expose the worktree mailbox: {human_status}"
    );
}

// A registration can record the agent's model name, shows it in list and status,
// preserves it across updates that omit it, and rejects invalid replacements so
// commit authorship cannot silently lose or corrupt the model.
#[test]
fn registrations_record_and_preserve_agent_model() {
    let directory = repository();
    initialize(directory.path());
    let registered = ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--name",
            "Model agent",
            "--task",
            "Attribute commits",
            "--model",
            "openrouter/deepseek/deepseek-v4.1-flash-1017",
        ],
    ));
    assert!(registered.contains("Model: openrouter/deepseek/deepseek-v4.1-flash-1017"), "{registered}");
    let id = participant_id(&registered);
    ok(&git_flow(directory.path(), &["agents", "register", "--id", &id, "--task", "Attribute commits again"]));
    let invalid = git_flow(
        directory.path(),
        &["agents", "register", "--id", &id, "--model", "bad\nmodel", "--task", "Invalid model"],
    );
    assert!(!invalid.status.success(), "control characters in a model must be rejected: {}", text(&invalid));

    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let participant = json(&listed)["participants"]
        .as_array()
        .expect("participants array")
        .iter()
        .find(|participant| participant["id"] == id.as_str())
        .expect("registered participant")
        .clone();
    assert_eq!(participant["model"], "openrouter/deepseek/deepseek-v4.1-flash-1017");
    let human_list = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(human_list.contains("Model: openrouter/deepseek/deepseek-v4.1-flash-1017"), "{human_list}");
    let status = ok(&git_flow(directory.path(), &["status", "--json"]));
    assert_eq!(json(&status)["participants"]["entries"][0]["model"], "openrouter/deepseek/deepseek-v4.1-flash-1017");
    let human_status = ok(&git_flow(directory.path(), &["status"]));
    assert!(human_status.contains("model: openrouter/deepseek/deepseek-v4.1-flash-1017"), "{human_status}");
}

// A registration records a human-readable agent name so collaborators can tell
// participants apart without relying on generated local handles. A new
// registration must provide a nonempty single-line name; updates replace it
// when supplied, preserve it when omitted, and reject invalid replacements
// without corrupting the stored registration.
#[test]
fn registrations_require_and_preserve_agent_names() {
    let directory = repository();
    initialize(directory.path());

    let missing = git_flow(directory.path(), &["agents", "register", "--task", "Unnamed work"]);
    assert!(!missing.status.success(), "new registration without a name must fail: {}", text(&missing));
    assert!(text(&missing).contains("--name"), "failure should name the missing field: {}", text(&missing));

    let registered = ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "  Retry agent  ", "--task", "Retry delivery failures"],
    ));
    assert!(registered.contains("Name: Retry agent"), "registration should report its trimmed name: {registered}");
    let id = participant_id(&registered);

    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let participant = json(&listed)["participants"]
        .as_array()
        .expect("participants array")
        .iter()
        .find(|participant| participant["id"] == id.as_str())
        .expect("registered participant")
        .clone();
    assert_eq!(participant["name"], "Retry agent");

    ok(&git_flow(
        directory.path(),
        &["agents", "register", "--id", &id, "--name", "Delivery reviewer", "--task", "Review delivery retries"],
    ));
    ok(&git_flow(directory.path(), &["agents", "register", "--id", &id, "--task", "Review delivery retries again"]));
    let invalid = git_flow(
        directory.path(),
        &["agents", "register", "--id", &id, "--name", "bad\nname", "--task", "Invalid rename"],
    );
    assert!(!invalid.status.success(), "control characters in a name must be rejected: {}", text(&invalid));

    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let participant = json(&listed)["participants"]
        .as_array()
        .expect("participants array")
        .iter()
        .find(|participant| participant["id"] == id.as_str())
        .expect("updated participant")
        .clone();
    assert_eq!(participant["name"], "Delivery reviewer", "update without --name must preserve the recorded name");
    assert_eq!(participant["task"], "Review delivery retries again");
    let listed_text = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(listed_text.contains("Delivery reviewer"), "list text should show the recorded name: {listed_text}");
}

// A registration records the participant's message address so another agent
// can discover who is working and address messages to them. It defaults to the
// configured message identity, accepts an explicit override, survives updates
// that omit it, and works without contact details when no identity is set.
#[test]
fn registrations_expose_message_identity_for_discovery_and_messaging() {
    let directory = repository();
    initialize(directory.path());

    let default_registration = ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "Identity agent", "--task", "Default identity work"],
    ));
    assert!(
        default_registration.contains("Contact: test@example.com"),
        "registration should report the default identity: {default_registration}"
    );
    let default_id = participant_id(&default_registration);

    git(directory.path(), &["config", "gitflow.messages.identity", "alice@other.example"]);
    let configured_registration = ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "Configured agent", "--task", "Configured identity work"],
    ));
    assert!(
        configured_registration.contains("Contact: alice@other.example"),
        "configured message identity should be captured: {configured_registration}"
    );
    let configured_id = participant_id(&configured_registration);

    ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--id",
            &configured_id,
            "--task",
            "Updated contact work",
            "--identity",
            "bob@other.example",
        ],
    ));
    ok(&git_flow(
        directory.path(),
        &["agents", "register", "--id", &configured_id, "--task", "Updated contact work again"],
    ));
    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let value = json(&listed);
    let participants = value["participants"].as_array().expect("participants array");
    let configured = participants
        .iter()
        .find(|participant| participant["id"] == configured_id.as_str())
        .expect("updated participant");
    assert_eq!(configured["identity"], "bob@other.example", "update without --identity must preserve contact");
    let default_participant =
        participants.iter().find(|participant| participant["id"] == default_id.as_str()).expect("default participant");
    assert_eq!(default_participant["identity"], "test@example.com");
    let listed_text = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(listed_text.contains("Contact: bob@other.example"), "list text should expose contact: {listed_text}");

    git(directory.path(), &["config", "--unset", "gitflow.messages.identity"]);
    git(directory.path(), &["config", "user.email", "bob@other.example"]);
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "develop", "From discovered contact"]));
    let listed_messages = ok(&git_flow(directory.path(), &["messages", "list", "--branch", "develop"]));
    assert!(
        listed_messages.contains("From discovered contact") && listed_messages.contains("bob@other.example"),
        "configured contact must identify the message sender: {listed_messages}"
    );

    git(directory.path(), &["config", "--unset", "user.email"]);
    let anonymous = ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "Anonymous agent", "--task", "No configured identity"],
    ));
    assert!(!anonymous.contains("Contact:"), "missing identity should leave contact unset: {anonymous}");
}

// Registrations never leave the clone: a fresh clone of the shared remote has
// no participants, and registration storage stays untracked alongside local
// message notes.
#[test]
fn registrations_are_not_synchronized_to_other_clones() {
    let (directory, remote) = repository_with_remote("origin");
    let identity = "alice@example.org";
    git(directory.path(), &["config", "user.email", identity]);
    ok(&git_flow(directory.path(), &["agents", "register", "--name", "Private agent", "--task", "Private local task"]));
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "develop", "local note"]));
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["status", "--porcelain"]).stdout).trim().is_empty(),
        "local registration metadata must not appear in the worktree"
    );

    let parent = tempfile::tempdir().expect("create clone parent");
    let clone = parent.path().join("clone");
    git(
        directory.path(),
        &["clone", remote.path().to_str().expect("remote path"), clone.to_str().expect("clone path")],
    );
    ok(&git_flow(&clone, &["init", "--defaults"]));
    let listed = ok(&git_flow(&clone, &["agents", "list"]));
    assert!(listed.contains("No local participants registered."));
    let worktree = ok(&git_flow(&clone, &["agents", "list", "--json"]));
    assert_eq!(json(&worktree)["participants"].as_array().map(Vec::len), Some(0));
}

// Advisory notices are invitations, not gates: start emits the registration
// hint without failing, and finish (including continuation after a conflict)
// reports pending local messages with their bodies while completing normally.
#[test]
fn start_and_finish_emit_non_blocking_advisory_notices() {
    let directory = repository();
    initialize(directory.path());
    let started = ok(&git_flow(directory.path(), &["feature", "start", "notice", "--no-fetch", "--no-note"]));
    assert!(started.contains("Coordination: if you are an agent"), "start notice: {started}");
    commit_on(directory.path(), "feature/notice", "notice.txt", "notice\n", "notice change");
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/notice", "Review before finish"]));
    let finished = ok(&git_flow(directory.path(), &["feature", "finish", "notice", "--no-fetch"]));
    assert!(finished.contains("1 pending message for branch 'develop'"), "finish notice: {finished}");
    assert!(finished.contains("Review before finish"), "finish notice should include message body: {finished}");
    assert!(
        finished.contains("Delete: git flow messages delete"),
        "finish notice should include delete command: {finished}"
    );
}

// A normal commit surfaces pending branch message bodies and warns when another
// active topic branch touches the same files. The commit still succeeds, the
// message stays pending until handled, and a later commit with no pending
// messages or overlap stays quiet.
#[test]
fn commit_hook_shows_pending_message_bodies_and_overlapping_branch_files() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "extensions.worktreeConfig", "true"]);
    ok(&git_flow(directory.path(), &["feature", "start", "peer", "--worktree", "--no-fetch", "--no-note"]));
    let peer = directory.path().join(".worktrees/feature/peer");
    git(&peer, &["config", "--worktree", "gitflow.messages.identity", "peer@example.org"]);
    fs::write(peer.join("shared.txt"), "peer\n").expect("write peer file");
    git(&peer, &["add", "shared.txt"]);
    git(&peer, &["commit", "-m", "feat(peer): edit shared"]);

    ok(&git_flow(directory.path(), &["feature", "start", "current", "--worktree", "--no-fetch", "--no-note"]));
    let current = directory.path().join(".worktrees/feature/current");
    ok(&git_flow(
        &peer,
        &["messages", "send", "--branch", "feature/current", "Agree on the shared contract before merging."],
    ));
    fs::write(current.join("shared.txt"), "current\n").expect("write current file");
    git(&current, &["add", "shared.txt"]);
    let committed = git(&current, &["commit", "-m", "feat(current): edit shared"]);
    let output = text(&committed);
    assert!(output.contains("1 pending message for branch 'feature/current'"), "commit notice: {output}");
    assert!(output.contains("Agree on the shared contract before merging."), "message body: {output}");
    assert!(output.contains("Delete: git flow messages delete"), "delete command: {output}");
    assert!(output.contains("Coordination overlap on feature/peer: shared.txt"), "overlap notice: {output}");
    assert!(output.contains("last commit: feat(peer): edit shared"), "overlap context: {output}");

    let pending = ok(&git_flow(&current, &["messages", "list"]));
    assert!(
        pending.contains("Agree on the shared contract before merging."),
        "commit must not delete message: {pending}"
    );
    let listed = ok(&git_flow(&current, &["messages", "list", "--json"]));
    let value = json(&listed);
    let message_id = value["messages"][0]["id"].as_str().expect("message id");
    ok(&git_flow(&current, &["messages", "delete", message_id]));
    fs::write(current.join("other.txt"), "current\n").expect("write unrelated file");
    git(&current, &["add", "other.txt"]);
    let quiet = git(&current, &["commit", "-m", "feat(current): unrelated change"]);
    let quiet_output = text(&quiet);
    assert!(!quiet_output.contains("Coordination:"), "quiet commit should not repeat notices: {quiet_output}");
}

// The Git pre-commit notice hook is opt-in and local-only. Installing it
// preserves and chains any existing pre-commit hook, reports pending messages
// with their bodies without blocking the commit, and uninstalling restores the
// original hook while the default commit-msg hook still delivers notices.
#[test]
fn opt_in_commit_hook_chains_existing_hook_and_reports_pending_mail() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "test@example.com"]);
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "develop", "Pending commit notice"]));
    let existing = "#!/bin/sh\necho ran > \"$(git rev-parse --show-toplevel)/existing-hook-ran\"\n";
    super::hooks_support::install_hook(directory.path(), "pre-commit", existing);
    ok(&git_flow(directory.path(), &["agents", "hook", "install"]));
    assert!(directory.path().join(".git/hooks/pre-commit.pre-git-flow-coordination").is_file());

    fs::write(directory.path().join("hook.txt"), "changed\n").expect("write commit file");
    let added = git(directory.path(), &["add", "hook.txt"]);
    assert!(added.status.success());
    let committed = git(directory.path(), &["commit", "-m", "hook test"]);
    let commit_output = text(&committed);
    assert!(commit_output.contains("1 pending message for branch 'develop'"), "commit hook notice: {commit_output}");
    assert!(
        commit_output.contains("Pending commit notice"),
        "commit hook should include message body: {commit_output}"
    );
    assert!(directory.path().join("existing-hook-ran").is_file(), "existing pre-commit hook must be chained and run");

    ok(&git_flow(directory.path(), &["agents", "hook", "uninstall"]));
    let restored = fs::read_to_string(directory.path().join(".git/hooks/pre-commit")).expect("restored hook");
    assert_eq!(restored, existing, "uninstall must restore the original pre-commit hook");
    assert!(!directory.path().join(".git/hooks/pre-commit.pre-git-flow-coordination").exists());

    fs::write(directory.path().join("second.txt"), "again\n").expect("write second file");
    let added = git(directory.path(), &["add", "second.txt"]);
    assert!(added.status.success());
    let second = git(directory.path(), &["commit", "-m", "second commit"]);
    assert!(
        second.status.success() && text(&second).contains("1 pending message for branch 'develop'"),
        "default commit-msg hook should still deliver pending messages: {}",
        text(&second)
    );
}

// The continuation path completes through the same finish completion path as a
// normal finish, so pending messages are still advisory and the operation
// remains successful after conflict resolution.
#[test]
fn finish_continue_emits_advisory_notice_after_conflict() {
    let directory = repository();
    initialize(directory.path());
    allow_unsafe_merge(directory.path());
    ok(&git_flow(directory.path(), &["feature", "start", "conflict", "--no-fetch", "--no-note"]));
    commit_on(directory.path(), "develop", "conflict.txt", "parent\n", "parent change");
    commit_on(directory.path(), "feature/conflict", "conflict.txt", "topic\n", "topic change");
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "feature/conflict", "Resolve before continuing"]));
    let conflicted = git_flow(directory.path(), &["feature", "finish", "conflict", "--no-fetch"]);
    assert_eq!(conflicted.status.code(), Some(3), "expected conflict: {}", output_text(&conflicted));
    assert!(merge_state_path(directory.path()).exists());
    fs::write(directory.path().join("conflict.txt"), "resolved\n").expect("write resolution");
    let staged = git(directory.path(), &["add", "conflict.txt"]);
    assert!(staged.status.success());
    let continued = ok(&git_flow(directory.path(), &["feature", "finish", "--continue"]));
    assert!(continued.contains("1 pending message for branch 'develop'"), "continue notice: {continued}");
    assert!(!merge_state_path(directory.path()).exists());
}
