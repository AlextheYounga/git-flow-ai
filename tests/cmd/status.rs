use std::{fs, path::Path, process::Output};

use super::{
    support::{git, git_flow, git_flow_with_env, initialize, repository},
    update_support::setup_topic_update_conflict,
};

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).expect("valid JSON output")
}

fn commit(directory: &Path, file: &str, contents: &str, message: &str) {
    fs::write(directory.join(file), contents).expect("write committed file");
    let added = git(directory, &["add", file]);
    assert!(added.status.success(), "git add failed: {}", text(&added));
    let committed = git(directory, &["commit", "-m", message]);
    assert!(committed.status.success(), "git commit failed: {}", text(&committed));
}

// The JSON briefing combines live checkout facts, configured flow relationships,
// recorded planning context, and coordination state. It must report an ahead
// topic with staged and untracked changes as reportable success, preserve the
// note and post-anchor commit history, and distinguish local history from
// last-fetched remote history. Human output references the note by anchor hash
// and leaves change paths and history to git status and git log.
#[test]
fn status_reports_current_branch_relationships_context_and_changes() {
    let directory = repository();
    initialize(directory.path());
    ok(&git_flow(directory.path(), &["feature", "start", "brief", "--no-fetch"]));
    ok(&git_flow(
        directory.path(),
        &["notes", "add", "--branch", "--kind", "intent", "--message", "Ship a reliable branch briefing."],
    ));
    commit(directory.path(), "work.txt", "work\n", "feat(brief): add work");
    fs::write(directory.path().join("staged.txt"), "staged\n").expect("write staged file");
    let added = git(directory.path(), &["add", "staged.txt"]);
    assert!(added.status.success(), "git add staged failed: {}", text(&added));
    fs::write(directory.path().join("untracked.txt"), "untracked\n").expect("write untracked file");

    let output = ok(&git_flow(directory.path(), &["status", "--json"]));
    let value = json(&output);
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["complete"], true, "current status should be complete: {output}");
    assert_eq!(value["branch"]["name"], "feature/brief");
    assert_eq!(value["branch"]["flow_role"], "topic");
    assert_eq!(value["branch"]["topic_type"], "feature");
    assert_eq!(value["branch"]["checkout"]["state"], "current");
    assert_eq!(value["branch"]["changes"]["state"], "dirty");
    assert_eq!(value["branch"]["changes"]["staged"], 1);
    assert_eq!(value["branch"]["changes"]["untracked"], 1);
    assert_eq!(value["branch"]["operation"]["state"], "none");
    assert_eq!(value["base"]["state"], "configured");
    assert_eq!(value["base"]["parent"], "develop");
    assert_eq!(value["base"]["local"]["state"], "ahead");
    assert_eq!(value["base"]["local"]["source"], "local_history");
    assert_eq!(value["base"]["local"]["includes_reference"], true);
    assert_eq!(value["base"]["local"]["ahead"], 2);
    assert_eq!(value["upstream"]["state"], "unconfigured");
    assert_eq!(value["context"]["state"], "available");
    assert_eq!(value["context"]["note"]["state"], "present");
    assert!(
        value["context"]["note"]["content"]
            .as_str()
            .expect("note content")
            .contains("Ship a reliable branch briefing."),
        "planning note should be included: {output}"
    );
    assert_eq!(value["context"]["commits"]["total"], 1);
    assert_eq!(value["context"]["commits"]["entries"][0]["subject"], "feat(brief): add work");
    assert_eq!(value["messages"]["identity"], "test@example.com");
    assert_eq!(value["messages"]["identity_source"], "user.email");
    assert_eq!(value["messages"]["branch"], "feature/brief");
    assert_eq!(value["messages"]["pending"]["total"], 0);
    assert_eq!(value["participants"]["total"], 0);
    assert_eq!(value["worktrees"]["entries"][0]["branch"], "feature/brief");
    let worktree = &value["worktrees"]["entries"][0];
    assert_eq!(worktree["diff_stat"]["files"], 1);
    assert_eq!(worktree["diff_stat"]["insertions"], 1);
    assert_eq!(worktree["diff_stat"]["deletions"], 0);
    assert_eq!(worktree["untracked_files"], 1);
    assert_eq!(value["attention"].as_array().map(Vec::len), Some(0));

    let human = ok(&git_flow(directory.path(), &["status"]));
    assert!(human.starts_with("feature/brief → develop"), "human branch header: {human}");
    assert!(human.contains("2 ahead of develop"), "parent relation shows when no upstream conveys it: {human}");
    assert!(human.contains("Planning note: "), "human references the note by anchor hash: {human}");
    assert!(
        !human.contains("Ship a reliable branch briefing."),
        "human output must not restate the note body; JSON and recall carry it: {human}"
    );
    assert!(!human.contains("staged.txt"), "change paths belong to git status, not human status: {human}");
    assert!(!human.contains("untracked.txt"), "change paths belong to git status, not human status: {human}");
    assert!(!human.contains("upstream not configured"), "unconfigured upstream is not human-status news: {human}");
    assert!(human.contains("⇣1 +1 -0 ?"), "worktree diff summary mirrors prompt diffstats plus untracked: {human}");
}

// Registrations and messages are actionable coordination context. Status shows
// the named participant, contact identity, worktree cross-reference, and full
// pending branch message body, while remaining read-only: it neither handles
// the message nor changes message notes.
#[test]
fn status_reports_named_participants_and_pending_messages_without_mutation() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--name",
            "Review agent",
            "--task",
            "Review status output",
            "--model",
            "openai/gpt-5.6-sol",
        ],
    ));
    ok(&git_flow(
        directory.path(),
        &["messages", "send", "--branch", "develop", "Please check the branch relationship."],
    ));
    git(directory.path(), &["config", "user.email", "test@example.com"]);
    let notes_before =
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "refs/notes/messages/local"]).stdout)
            .trim()
            .to_owned();

    let output = ok(&git_flow(directory.path(), &["status", "--json"]));
    let value = json(&output);
    assert_eq!(value["messages"]["state"], "available");
    assert_eq!(value["messages"]["branch"], "develop");
    assert_eq!(value["messages"]["pending"]["total"], 1);
    assert_eq!(value["messages"]["pending"]["entries"][0]["body"], "Please check the branch relationship.");
    assert_eq!(value["messages"]["pending"]["entries"][0]["from"], "bob@example.org");
    assert_eq!(value["messages"]["pending"]["entries"][0]["external"], false);
    assert_eq!(value["participants"]["total"], 1);
    let participant = &value["participants"]["entries"][0];
    assert_eq!(participant["name"], "Review agent");
    assert_eq!(participant["identity"], "bob@example.org");
    assert_eq!(participant["model"], "openai/gpt-5.6-sol");
    assert_eq!(participant["task"], "Review status output");
    assert_eq!(participant["last_observed_activity"]["kind"], "message");
    let participant_id = participant["id"].as_str().expect("participant id");
    let worktree = &value["worktrees"]["entries"][0];
    assert_eq!(worktree["reported_participant_ids"][0], participant_id);

    let human = ok(&git_flow(directory.path(), &["status"]));
    assert!(human.contains("Review agent"), "participant name should be primary: {human}");
    assert!(human.contains("contact: bob@example.org"), "participant contact should be shown: {human}");
    assert!(human.contains("model: openai/gpt-5.6-sol"), "participant model should be shown: {human}");
    assert!(human.contains("last observed activity:"), "participant observed activity should be shown: {human}");
    assert!(human.contains("Please check the branch relationship."), "message body should be readable: {human}");
    assert!(human.contains("(1 pending)"), "human status should report pending messages: {human}");
    assert!(human.contains("git flow messages reply"), "reply command hint should be shown: {human}");
    let worktrees_at = human.find("\nWorktrees:").expect("merged worktrees view");
    let agent_at = human.find("Review agent").expect("nested participant");
    assert!(worktrees_at < agent_at, "participant must nest under its worktree: {human}");

    let notes_after =
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "refs/notes/messages/local"]).stdout)
            .trim()
            .to_owned();
    assert_eq!(notes_before, notes_after, "status must not mutate message notes");
    let listed = ok(&git_flow(directory.path(), &["agents", "list", "--json"]));
    assert_eq!(json(&listed)["participants"].as_array().map(Vec::len), Some(1));
}

// A selected branch does not have to be checked out. Status still reports its
// base divergence, note anchor, and post-anchor history, while clearly marking
// checkout and working-change facts unavailable instead of claiming a clean
// tree. Unknown branch names remain command errors.
#[test]
fn status_handles_an_unchecked_out_branch_and_rejects_unknown_branches() {
    let directory = repository();
    initialize(directory.path());
    ok(&git_flow(directory.path(), &["feature", "start", "other", "--no-fetch"]));
    commit(directory.path(), "other.txt", "other\n", "feat(other): add work");
    let checked_out = git(directory.path(), &["checkout", "develop"]);
    assert!(checked_out.status.success(), "checkout develop failed: {}", text(&checked_out));
    commit(directory.path(), "develop.txt", "develop\n", "feat: advance develop");

    let output = ok(&git_flow(directory.path(), &["status", "feature/other", "--json"]));
    let value = json(&output);
    assert_eq!(value["branch"]["name"], "feature/other");
    assert_eq!(value["branch"]["checkout"]["state"], "not_checked_out");
    assert_eq!(value["branch"]["changes"]["state"], "unavailable");
    assert_eq!(value["branch"]["operation"]["state"], "unavailable");
    assert_eq!(value["complete"], false, "unavailable checkout facts must be explicit: {output}");
    assert_eq!(value["base"]["local"]["state"], "diverged");
    assert_eq!(value["base"]["local"]["behind"], 1);
    assert_eq!(value["context"]["note"]["state"], "absent");
    assert_eq!(value["context"]["commits"]["total"], 1);

    let human = ok(&git_flow(directory.path(), &["status", "feature/other"]));
    assert!(human.contains("not checked out in any worktree"), "human checkout state: {human}");
    assert!(!human.contains("working tree clean"), "unavailable changes must not claim clean: {human}");
    assert!(human.contains("diverged from develop"), "human base divergence: {human}");
    assert!(human.contains("git flow update"), "sync hint for a diverged branch: {human}");

    let missing = git_flow(directory.path(), &["status", "feature/missing"]);
    assert!(!missing.status.success(), "unknown branch must fail");
    assert!(text(&missing).contains("feature/missing"), "error should identify the branch: {}", text(&missing));
}

// A paused update leaves Git merge state and git-flow continuation state. The
// status briefing must recover the exact action, step, target, and
// continue/abort commands so a returning agent knows how to resume safely.
// Conflict paths themselves belong to git status in the worktree.
#[test]
fn status_reports_paused_operations_and_conflicts() {
    let directory = setup_topic_update_conflict("merge");
    let output = ok(&git_flow(directory.path(), &["status", "--json"]));
    let value = json(&output);
    assert_eq!(value["branch"]["name"], "feature/x");
    assert_eq!(value["branch"]["changes"]["conflicts"], 1);
    assert_eq!(value["branch"]["operation"]["state"], "in_progress");
    assert_eq!(value["branch"]["operation"]["action"], "update");
    assert_eq!(value["branch"]["operation"]["step"], "merge");
    assert_eq!(value["branch"]["operation"]["target_branch"], "develop");
    assert_eq!(value["branch"]["operation"]["continue_command"], "git flow update --continue");
    assert_eq!(value["branch"]["operation"]["abort_command"], "git flow update --abort");

    let human = ok(&git_flow(directory.path(), &["status"]));
    assert!(
        human.contains("⚠ update in progress (step merge → develop)"),
        "paused flow operation leads the warnings: {human}"
    );
    assert!(
        human.contains("continue: git flow update --continue · abort: git flow update --abort"),
        "resume commands: {human}"
    );
    assert!(!human.contains("conflict.txt"), "conflict paths belong to git status, not human status: {human}");
}

// A detached HEAD has live checkout and change facts but no branch identity,
// base, upstream, or branch context. Those sections must remain explicitly
// unavailable and the briefing must mark itself incomplete instead of inventing
// a branch relationship.
#[test]
fn status_reports_detached_head_with_explicit_unavailability() {
    let directory = repository();
    initialize(directory.path());
    let detached = git(directory.path(), &["checkout", "--detach", "HEAD"]);
    assert!(detached.status.success(), "detach failed: {}", text(&detached));

    let output = ok(&git_flow(directory.path(), &["status", "--json"]));
    let value = json(&output);
    assert_eq!(value["branch"]["name"], serde_json::Value::Null);
    assert_eq!(value["branch"]["detached"], true);
    assert_eq!(value["branch"]["checkout"]["state"], "current");
    assert_eq!(value["base"]["state"], "unavailable");
    assert_eq!(value["upstream"]["state"], "unavailable");
    assert_eq!(value["context"]["state"], "unavailable");
    assert_eq!(value["complete"], false);

    let human = ok(&git_flow(directory.path(), &["status"]));
    assert!(human.starts_with("detached HEAD"), "detached heading: {human}");
    assert!(human.contains("base unavailable"), "detached base state: {human}");
}

// Shared configuration drift is an actionable exception surfaced in Attention
// without preventing the rest of the branch briefing from being reported or
// changing its successful exit status.
#[test]
fn status_surfaces_shared_config_drift_in_attention() {
    let directory = repository();
    initialize(directory.path());
    fs::write(
        directory.path().join(".gitflow"),
        "[gitflow]\n\tversion = 1.0\n[gitflow \"branch.feature\"]\n\ttype = topic\n\tparent = release\n\tprefix = feature/\n\tstartPoint = develop\n",
    )
    .expect("write shared config");
    let output = ok(&git_flow(directory.path(), &["status", "--json"]));
    let value = json(&output);
    let attention = value["attention"].as_array().expect("attention array");
    assert!(
        attention.iter().any(|item| item["kind"] == "config_drift"),
        "shared config drift should be reported: {output}"
    );
    assert!(
        attention.iter().any(|item| item["message"]
            .as_str()
            .is_some_and(|message| message.contains("gitflow.branch.feature.parent"))),
        "drift should identify the differing key: {output}"
    );
    assert_eq!(value["complete"], true, "drift is reportable without losing branch facts: {output}");

    let human = ok(&git_flow(directory.path(), &["status"]));
    let drift_at = human.find("gitflow.branch.feature.parent").expect("human drift attention");
    let quiet_at = human.find("no pending messages").expect("closing quiet line");
    assert!(drift_at < quiet_at, "attention must lead the briefing, not trail it: {human}");
}

// Human output must stay readable in narrow terminal tabs: when a width is
// known (here forced through COLUMNS, as a pager would), no line exceeds it,
// wrapped continuations keep the line's indent, and no token is lost — the
// reply command and model string survive whitespace normalization intact,
// and even an unbreakable 41-character task token is split rather than
// overflowing. An invalid COLUMNS leaves output unwrapped, as captured
// output without a known width always has.
#[test]
fn status_human_output_wraps_to_terminal_width_without_losing_tokens() {
    let directory = repository();
    initialize(directory.path());
    ok(&git_flow(directory.path(), &["feature", "start", "wrapdemo", "--no-fetch"]));
    let long_token = format!("{}END", "a".repeat(38));
    git(directory.path(), &["config", "user.email", "bob@example.org"]);
    ok(&git_flow(
        directory.path(),
        &[
            "agents",
            "register",
            "--name",
            "Wrap agent",
            "--task",
            &format!("review {long_token} carefully"),
            "--model",
            "openai/gpt-5.6-sol",
        ],
    ));
    ok(&git_flow(
        directory.path(),
        &["messages", "send", "--branch", "feature/wrapdemo", "Please check the wrapping."],
    ));
    git(directory.path(), &["config", "user.email", "test@example.com"]);

    let output = ok(&git_flow(directory.path(), &["status", "--json"]));
    let message_id =
        json(&output)["messages"]["pending"]["entries"][0]["id"].as_str().expect("pending message id").to_owned();

    for width in ["48", "24"] {
        let limit: usize = width.parse().expect("test width");
        let human = ok(&git_flow_with_env(directory.path(), &["status"], &[("COLUMNS", width)]));
        assert!(human.lines().all(|line| line.chars().count() <= limit), "COLUMNS={width} lines must fit: {human}");
        let normalized = human.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            normalized.contains(&format!("git flow messages reply {} ", &message_id[..16])),
            "reply command must survive wrapping at width {width}: {human}"
        );
        assert!(normalized.contains("openai/gpt-5.6-sol"), "model token must survive width {width}: {human}");
        let compact: String = human.chars().filter(|character| !character.is_whitespace()).collect();
        assert!(compact.contains(&long_token), "unbreakable token must not be lost at width {width}: {human}");
    }

    let wrapped = ok(&git_flow_with_env(directory.path(), &["status"], &[("COLUMNS", "48")]));
    let participant_continuations = wrapped
        .lines()
        .filter(|line| {
            line.starts_with("      ") && !line.starts_with("        ") && !line.starts_with("      Wrap agent")
        })
        .count();
    assert!(participant_continuations >= 2, "participant line must wrap with hanging indent: {wrapped}");
    assert!(
        wrapped.lines().any(|line| line.starts_with("        ") && !line.contains("last observed activity:")),
        "activity line must wrap with hanging indent: {wrapped}"
    );

    let unwrapped = ok(&git_flow_with_env(directory.path(), &["status"], &[("COLUMNS", "")]));
    assert!(
        unwrapped
            .lines()
            .any(|line| line.starts_with("      Wrap agent") && line.contains("model: openai/gpt-5.6-sol")),
        "invalid COLUMNS must leave the participant line unwrapped: {unwrapped}"
    );
}
