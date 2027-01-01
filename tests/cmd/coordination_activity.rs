use std::{fs, path::Path, process::Output};

use super::integrate_support::{commit_on, merge_state_path, output_text};
use super::support::{allow_unsafe_merge, git, git_flow, initialize, repository};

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

fn head(directory: &Path) -> String {
    String::from_utf8_lossy(&git(directory, &["rev-parse", "HEAD"]).stdout).trim().to_owned()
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

// Persistent reports carry last observed activity related to the reported work:
// the latest reflog update on a reported branch (time, Git actor, commit,
// subject) and coordination messages by the reported identity. The same
// observation appears in status, and human output labels it as observed rather
// than a live activity claim.
#[test]
fn persistent_reports_include_last_observed_branch_and_message_activity() {
    let directory = repository();
    initialize(directory.path());
    let repo = directory.path();
    git(repo, &["config", "user.name", "Agent Alpha"]);
    git(repo, &["config", "user.email", "alpha@example.org"]);
    git(repo, &["config", "gitflow.messages.identity", "alpha@example.org"]);
    ok(&git_flow(repo, &["feature", "start", "alpha", "--no-fetch", "--no-note"]));
    let registered = ok(&git_flow(
        repo,
        &["agents", "register", "--name", "Agent Alpha", "--task", "Alpha work", "--model", "openai/gpt-5.6-sol"],
    ));
    fs::write(repo.join("alpha.txt"), "alpha\n").expect("write alpha file");
    git(repo, &["add", "alpha.txt"]);
    git(repo, &["commit", "-m", "feat(alpha): add alpha"]);
    let commit = head(repo);

    let listed = ok(&git_flow(repo, &["agents", "list", "--json"]));
    let value = json(&listed);
    let participant = &value["participants"][0];
    assert_eq!(participant["name"], "Agent Alpha");
    assert_eq!(participant["id"], participant_id(&registered).as_str());
    let activity = &participant["last_observed_activity"];
    assert_eq!(activity["kind"], "branch_reflog");
    assert_eq!(activity["branch"], "feature/alpha");
    assert_eq!(activity["commit"], commit.as_str());
    assert!(activity["observed_at"].as_i64().is_some());
    let actor = activity["actor"].as_str().expect("Git actor");
    assert!(actor.contains("Agent Alpha <alpha@example.org>"), "actor: {actor}");
    assert!(
        activity["summary"].as_str().expect("reflog summary").contains("feat(alpha): add alpha"),
        "activity summary: {activity}"
    );
    let human = ok(&git_flow(repo, &["agents", "list"]));
    assert!(human.contains("Last observed activity:"), "human activity: {human}");
    assert!(human.contains("feature/alpha"), "human activity branch: {human}");
    assert!(human.contains(&commit[..7]), "human activity commit: {human}");

    ok(&git_flow(repo, &["messages", "send", "--branch", "develop", "Check develop boundary"]));
    let listed = ok(&git_flow(repo, &["agents", "list", "--json"]));
    let value = json(&listed);
    let activity = &value["participants"][0]["last_observed_activity"];
    assert_eq!(activity["kind"], "message");
    assert_eq!(activity["branch"], "develop");
    assert_eq!(activity["actor"], "alpha@example.org");
    assert_eq!(activity["summary"], "sent a message");

    let status = ok(&git_flow(repo, &["status", "--json"]));
    let status_value = json(&status);
    assert_eq!(status_value["participants"]["entries"][0]["last_observed_activity"], *activity);
    let human_status = ok(&git_flow(repo, &["status"]));
    assert!(human_status.contains("last observed activity:"), "status activity: {human_status}");
    assert!(human_status.contains("sent a message"), "status message activity: {human_status}");
}

// Participant reports are ordered by latest observed activity, with the report
// timestamp as fallback when no observation exists. This keeps recently active
// work first without hiding older reports.
#[test]
fn reports_sort_by_last_observed_activity_with_report_time_fallback() {
    let directory = repository();
    initialize(directory.path());
    let repo = directory.path();
    let agents = repo.join(".git/gitflow/agents");
    fs::create_dir_all(&agents).expect("create agent report directory");
    let observed = serde_json::json!({
        "id": "observed-agent",
        "name": "Observed agent",
        "task": "Has branch activity",
        "model": "test/model",
        "locations": [{"path": repo.to_str().expect("repo path"), "branch": "develop"}],
        "registered_at": 5,
        "updated_at": 5
    });
    let recent_report = serde_json::json!({
        "id": "recent-report",
        "name": "Recent report",
        "task": "Has only a report time",
        "model": "test/model",
        "locations": [],
        "registered_at": 100,
        "updated_at": 100
    });
    fs::write(agents.join("observed-agent.json"), serde_json::to_vec(&observed).expect("serialize report"))
        .expect("write observed report");
    fs::write(agents.join("recent-report.json"), serde_json::to_vec(&recent_report).expect("serialize report"))
        .expect("write recent report");

    let listed = ok(&git_flow(repo, &["agents", "list", "--json"]));
    let value = json(&listed);
    let participants = value["participants"].as_array().expect("participants array");
    assert_eq!(participants.len(), 2);
    assert_eq!(participants[0]["id"], "observed-agent");
    assert_eq!(participants[0]["last_observed_activity"]["kind"], "branch_reflog");
    assert_eq!(participants[1]["id"], "recent-report");
    assert!(participants[1].get("last_observed_activity").is_none());
}

// Legacy registrations without a model remain readable as "not reported".
// Updating one requires a model, and supplying it repairs the stored report, so
// every mutable registration ends with an explicit model.
#[test]
fn legacy_registration_without_model_remains_readable_and_update_requires_model() {
    let directory = repository();
    initialize(directory.path());
    let repo = directory.path();
    let agents = repo.join(".git/gitflow/agents");
    fs::create_dir_all(&agents).expect("create agent report directory");
    let legacy = serde_json::json!({
        "id": "legacy-agent",
        "name": "Legacy agent",
        "task": "Earlier work",
        "identity": "legacy@example.org",
        "locations": [{"path": repo.to_str().expect("repo path"), "branch": "develop"}],
        "registered_at": 10,
        "updated_at": 10
    });
    fs::write(agents.join("legacy-agent.json"), serde_json::to_vec(&legacy).expect("serialize legacy report"))
        .expect("write legacy report");

    let listed = json(&ok(&git_flow(repo, &["agents", "list", "--json"])));
    assert!(listed["participants"][0]["model"].is_null(), "legacy model should remain unreported: {listed}");
    let human = ok(&git_flow(repo, &["agents", "list"]));
    assert!(human.contains("Model: not reported"), "legacy model in list: {human}");
    let status = json(&ok(&git_flow(repo, &["status", "--json"])));
    assert!(status["participants"]["entries"][0]["model"].is_null(), "legacy model in status JSON: {status}");
    let status_human = ok(&git_flow(repo, &["status"]));
    assert!(status_human.contains("model: not reported"), "legacy model in status: {status_human}");

    let update_without_model =
        git_flow(repo, &["agents", "register", "--id", "legacy-agent", "--task", "Updated work"]);
    assert!(
        !update_without_model.status.success(),
        "updating a report without a model must require one: {}",
        text(&update_without_model)
    );
    assert!(text(&update_without_model).contains("--model"), "{}", text(&update_without_model));
    ok(&git_flow(
        repo,
        &["agents", "register", "--id", "legacy-agent", "--task", "Updated work", "--model", "new/model"],
    ));
    let updated = json(&ok(&git_flow(repo, &["agents", "list", "--json"])));
    assert_eq!(updated["participants"][0]["model"], "new/model");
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
    assert!(started.contains("--model \"<model name>\""), "start notice should request the required model: {started}");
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

// The Git pre-commit hook is installed locally by init and by the explicit
// hook install command. It preserves and chains any existing pre-commit hook,
// reports pending messages with their bodies without blocking the commit, and
// uninstalling restores the original hook while the default commit-msg hook
// still delivers notices.
#[test]
fn opt_in_commit_hook_chains_existing_hook_and_reports_pending_mail() {
    let directory = repository();
    let existing = "#!/bin/sh\necho ran > \"$(git rev-parse --show-toplevel)/existing-hook-ran\"\n";
    super::hooks_support::install_hook(directory.path(), "pre-commit", existing);
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "test@example.com"]);
    ok(&git_flow(directory.path(), &["messages", "send", "--branch", "develop", "Pending commit notice"]));
    ok(&git_flow(directory.path(), &["agents", "hook", "install"]));
    assert!(directory.path().join(".git/hooks/pre-commit.pre-git-flow").is_file());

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
    assert!(!directory.path().join(".git/hooks/pre-commit.pre-git-flow").exists());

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
