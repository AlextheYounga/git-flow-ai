use std::{fs, process::Output};

use super::support::{git, git_flow, initialize, repository, repository_with_remote};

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

// Registrations are persistent local clone reports shared by every linked
// worktree and the main checkout. They identify participants independently of
// worktrees, support several reported locations for one participant, keep
// reported intent separate from observed Git worktree facts, and cannot be
// removed through an unregister command.
#[test]
fn registrations_are_local_to_clone_and_list_observed_worktrees() {
    let directory = repository();
    initialize(directory.path());
    let main_id = participant_id(&ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "Main agent", "--task", "Main work", "--model", "test/model-main"],
    )));
    let started =
        ok(&git_flow(directory.path(), &["feature", "start", "topic", "--worktree", "--no-fetch", "--no-note"]));
    assert!(started.contains("Created worktree"), "start output: {started}");
    let worktree = directory.path().join(".worktrees/feature/topic");
    let worktree_id = participant_id(&ok(&git_flow(
        &worktree,
        &["agents", "register", "--name", "Topic agent", "--task", "Topic work", "--model", "test/model-topic"],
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
    assert_eq!(value["reports"].as_array().map(Vec::len), Some(2));
    let participants = value["reports"].as_array().expect("participants array");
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

    let unregister = git_flow(directory.path(), &["agents", "unregister", &main_id]);
    assert!(!unregister.status.success(), "agents unregister must not exist: {}", text(&unregister));
    let persisted = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    assert_eq!(json(&persisted)["reports"].as_array().map(Vec::len), Some(2));
    let repeated = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(repeated.contains("Main agent"));
    assert!(repeated.contains("Topic agent"));
    assert!(repeated.contains("Observed worktrees (Git facts and detected activity)"));
}

// A registration can record the agent's model name for session-matched
// commit authorship, shows it in list history, preserves it across updates
// that omit it, and rejects invalid replacements so commit authorship cannot
// silently lose or corrupt the model.
#[test]
fn registrations_record_and_preserve_agent_model() {
    let directory = repository();
    initialize(directory.path());
    let missing = git_flow(
        directory.path(),
        &["agents", "register", "--name", "Model agent", "--task", "Missing reported model"],
    );
    assert!(!missing.status.success(), "new registration without a model must fail: {}", text(&missing));
    assert!(text(&missing).contains("--model"), "failure should name the missing model field: {}", text(&missing));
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
    let participant = json(&listed)["reports"]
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
    assert!(json(&status).get("participants").is_none(), "status v2 must not expose registration reports");
    let human_status = ok(&git_flow(directory.path(), &["status"]));
    assert!(
        !human_status.contains("deepseek-v4.1-flash-1017"),
        "status must not present a registered model as detected activity: {human_status}"
    );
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

    let missing =
        git_flow(directory.path(), &["agents", "register", "--task", "Unnamed work", "--model", "test/model"]);
    assert!(!missing.status.success(), "new registration without a name must fail: {}", text(&missing));
    assert!(text(&missing).contains("--name"), "failure should name the missing field: {}", text(&missing));

    let registered = ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--name",
            "  Retry agent  ",
            "--task",
            "Retry delivery failures",
            "--model",
            "test/model",
        ],
    ));
    assert!(registered.contains("Name: Retry agent"), "registration should report its trimmed name: {registered}");
    let id = participant_id(&registered);

    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    let participant = json(&listed)["reports"]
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
    let participant = json(&listed)["reports"]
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
        &["agents", "register", "--name", "Identity agent", "--task", "Default identity work", "--model", "test/model"],
    ));
    assert!(
        default_registration.contains("Contact: test@example.com"),
        "registration should report the default identity: {default_registration}"
    );
    let default_id = participant_id(&default_registration);

    git(directory.path(), &["config", "gitflow.messages.identity", "alice@other.example"]);
    let configured_registration = ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--name",
            "Configured agent",
            "--task",
            "Configured identity work",
            "--model",
            "test/model",
        ],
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
    let participants = value["reports"].as_array().expect("participants array");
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
        &[
            "agents",
            "register",
            "--name",
            "Anonymous agent",
            "--task",
            "No configured identity",
            "--model",
            "test/model",
        ],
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
    ok(&git_flow(
        directory.path(),
        &["agents", "register", "--name", "Private agent", "--task", "Private local task", "--model", "test/model"],
    ));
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
    assert_eq!(json(&worktree)["reports"].as_array().map(Vec::len), Some(0));
}
