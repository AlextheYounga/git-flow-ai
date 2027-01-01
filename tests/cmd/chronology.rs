use std::{fs, path::Path, process::Output};

use serde_json::{Value, json};

use super::support::{git, git_flow, git_flow_with_input, git_with_env, initialize, repository};

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON output")
}

fn rev(directory: &Path, reference: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["rev-parse", reference]).stdout).trim().to_owned()
}

fn commit_at(directory: &Path, file: Option<(&str, &str)>, message: &str, seconds: i64) -> String {
    if let Some((name, contents)) = file {
        fs::write(directory.join(name), contents).expect("write committed file");
        git(directory, &["add", name]);
    }
    let date = format!("@{seconds} +0000");
    git_with_env(
        directory,
        &["commit", "--allow-empty", "-q", "-m", message],
        &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)],
    );
    rev(directory, "HEAD")
}

fn set_note_at(directory: &Path, notes_ref: Option<&str>, revision: &str, content: &str, seconds: i64) {
    let date = format!("@{seconds} +0000");
    let mut arguments = vec!["notes".to_owned()];
    if let Some(notes_ref) = notes_ref {
        arguments.push(format!("--ref={notes_ref}"));
    }
    arguments.extend(["add".to_owned(), "-f".to_owned(), "-m".to_owned(), content.to_owned(), revision.to_owned()]);
    let arguments = arguments.iter().map(String::as_str).collect::<Vec<_>>();
    git_with_env(directory, &arguments, &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)]);
}

fn seed_messages(directory: &Path, branch: &str, commit: &str, messages: &[(&str, &str, i64)]) {
    let records = messages
        .iter()
        .map(|(id, body, created_at)| {
            serde_json::to_string(&json!({
                "record": "message",
                "id": id,
                "branch": branch,
                "from": "alice@example.org",
                "body": body,
                "created_at": created_at,
            }))
            .expect("serialize message record")
        })
        .collect::<Vec<_>>()
        .join("\n");
    git(directory, &["notes", "--ref=refs/notes/messages/local", "add", "-f", "-m", &records, commit]);
}

// Messages are time-sensitive coordination. Every inspection surface must
// present them newest-first, expose their send time, and when bounded keep the
// newest messages instead of the oldest history.
#[test]
fn messages_are_newest_first_with_visible_times_and_newest_retained_when_bounded() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "-q", "develop"]);
    let tip = rev(directory.path(), "HEAD");
    let messages = [
        ("msg-1", "OLDEST message body", 100),
        ("msg-2", "message-2 body", 200),
        ("msg-3", "message-3 body", 300),
        ("msg-4", "message-4 body", 400),
        ("msg-5", "message-5 body", 500),
        ("msg-6", "NEWEST message body", 600),
    ];
    seed_messages(directory.path(), "develop", &tip, &messages);

    let listed = json(&ok(&git_flow(directory.path(), &["messages", "list", "--branch", "develop", "--json"])));
    let bodies = listed["messages"]
        .as_array()
        .expect("messages array")
        .iter()
        .map(|message| message["body"].as_str().expect("message body"))
        .collect::<Vec<_>>();
    assert_eq!(
        bodies,
        [
            "NEWEST message body",
            "message-5 body",
            "message-4 body",
            "message-3 body",
            "message-2 body",
            "OLDEST message body",
        ]
    );
    let human_messages = ok(&git_flow(directory.path(), &["messages", "list", "--branch", "develop"]));
    assert!(human_messages.contains("Sent: 1970-01-01T00:10:00Z"), "{human_messages}");
    assert!(
        human_messages.find("NEWEST message body") < human_messages.find("OLDEST message body"),
        "{human_messages}"
    );

    let status = json(&ok(&git_flow(directory.path(), &["status", "develop", "--json"])));
    let pending = &status["messages"]["pending"];
    assert_eq!(pending["total"], 6);
    assert_eq!(pending["returned"], 5);
    assert_eq!(pending["truncated"], true);
    let entries = pending["entries"].as_array().expect("pending entries");
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0]["body"], "NEWEST message body");
    assert_eq!(entries[0]["created_at"], 600);
    assert_eq!(entries[4]["body"], "message-2 body");
    assert!(
        entries.iter().all(|entry| entry["body"] != "OLDEST message body"),
        "bounded status must omit the oldest message, not the newest: {status}"
    );
    let human_status = ok(&git_flow(directory.path(), &["status", "develop"]));
    assert!(human_status.contains("NEWEST message body"), "{human_status}");
    assert!(!human_status.contains("OLDEST message body"), "{human_status}");
    assert!(human_status.contains("1970-01-01T00:10:00Z"), "{human_status}");

    let recall = json(&ok(&git_flow(directory.path(), &["recall", "--format", "json", "--max-bytes", "0"])));
    let recall_messages = recall["messages"].as_array().expect("recall messages");
    assert_eq!(recall_messages.len(), 6);
    assert_eq!(recall_messages[0]["body"], "NEWEST message body");
    assert_eq!(recall_messages[5]["body"], "OLDEST message body");
    let recall_text = ok(&git_flow(directory.path(), &["recall", "--format", "text", "--max-bytes", "0"]));
    assert!(recall_text.contains("at 1970-01-01T00:10:00Z"), "{recall_text}");
    assert!(recall_text.find("NEWEST message body") < recall_text.find("OLDEST message body"), "{recall_text}");

    let notice = ok(&git_flow(directory.path(), &["messages", "notice"]));
    assert!(notice.contains("6 pending messages for branch 'develop'"), "{notice}");
    assert!(notice.contains("NEWEST message body"), "{notice}");
    assert!(notice.contains("sent 1970-01-01T00:10:00Z"), "{notice}");
    assert!(!notice.contains("message-3 body"), "notice must keep only the newest three: {notice}");
    assert!(notice.find("NEWEST message body") < notice.find("message-4 body"), "{notice}");
}

// Notes are ordered by when the note itself was last updated, not by the
// annotated object's commit date, because an old branch anchor can receive a
// recent planning update.
#[test]
fn notes_are_newest_first_by_note_update_time() {
    let directory = repository();
    let older_commit = commit_at(directory.path(), Some(("older.txt", "older\n")), "older commit", 1_700_000_100);
    let newer_commit = commit_at(directory.path(), Some(("newer.txt", "newer\n")), "newer commit", 1_700_000_200);
    set_note_at(directory.path(), None, &newer_commit, "# Newer commit note", 1_700_000_300);
    set_note_at(directory.path(), None, &older_commit, "# Recently updated old note", 1_700_000_400);

    let listing = ok(&git_flow(directory.path(), &["notes", "list", "--plain"]));
    let lines = listing.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 2, "{listing}");
    assert!(lines[0].starts_with(&format!("{}  2023-11-14T22:20:00Z  ", &older_commit[..7])), "{listing}");
    assert!(lines[0].ends_with("Recently updated old note"), "{listing}");
    assert!(lines[1].starts_with(&format!("{}  2023-11-14T22:18:20Z  ", &newer_commit[..7])), "{listing}");

    set_note_at(directory.path(), None, &newer_commit, "# Newest note update", 1_700_000_500);
    let listing = ok(&git_flow(directory.path(), &["notes", "list", "--plain"]));
    let lines = listing.lines().collect::<Vec<_>>();
    assert!(lines[0].starts_with(&format!("{}  2023-11-14T22:21:40Z  ", &newer_commit[..7])), "{listing}");
    assert!(lines[0].ends_with("Newest note update"), "{listing}");
    assert!(lines[1].starts_with(&format!("{}  2023-11-14T22:20:00Z  ", &older_commit[..7])), "{listing}");
}

// Recall uses chronological order rather than match priority. A newer nearby
// match precedes an older direct match, and a recently updated note moves an
// older anchor ahead of a newer commit because that evidence changed later.
#[test]
fn recall_orders_commits_by_latest_evidence_change() {
    let directory = repository();
    fs::create_dir_all(directory.path().join("src/auth")).unwrap();
    let older_direct = commit_at(
        directory.path(),
        Some(("src/auth/session.rs", "session\n")),
        "feat(auth): direct old\n\ndecision: Store sessions separately.",
        1_700_000_100,
    );
    let newer_nearby = commit_at(
        directory.path(),
        Some(("src/auth/token.rs", "token\n")),
        "feat(auth): sibling new\n\nconstraint: Tokens share auth directory.",
        1_700_000_200,
    );
    let result = json(&ok(&git_flow(
        directory.path(),
        &["recall", "--path", "src/auth/session.rs", "--locality", "nearest", "--format", "json", "--max-bytes", "0"],
    )));
    assert_eq!(result["commits"][0]["id"], newer_nearby.as_str());
    assert_eq!(result["commits"][1]["id"], older_direct.as_str());
    let text = ok(&git_flow(
        directory.path(),
        &["recall", "--path", "src/auth/session.rs", "--locality", "nearest", "--format", "text", "--max-bytes", "0"],
    ));
    assert!(text.contains("2023-11-14T22:16:40Z"), "{text}");

    let branch_directory = repository();
    let anchor = commit_at(branch_directory.path(), None, "docs(git): note anchor for branch main", 1_700_001_000);
    let recent = commit_at(branch_directory.path(), Some(("recent.rs", "recent\n")), "feat: recent", 1_700_001_200);
    set_note_at(branch_directory.path(), None, &anchor, "# Updated planning note", 1_700_001_100);
    let before = json(&ok(&git_flow(branch_directory.path(), &["recall", "--format", "json", "--max-bytes", "0"])));
    assert_eq!(before["commits"][0]["id"], recent.as_str());
    assert_eq!(before["commits"][1]["id"], anchor.as_str());

    set_note_at(branch_directory.path(), None, &anchor, "# Newest planning update", 1_700_001_500);
    let after = json(&ok(&git_flow(branch_directory.path(), &["recall", "--format", "json", "--max-bytes", "0"])));
    assert_eq!(after["commits"][0]["id"], anchor.as_str());
    assert_eq!(after["commits"][0]["updated_at"], 1_700_001_500);
    assert_eq!(after["commits"][1]["id"], recent.as_str());
    assert_eq!(after["commits"][1]["updated_at"], 1_700_001_200);
}

// Status JSON must report post-anchor commits newest-first, preserve both the
// start and latest end of a long planning note, and expose the note's update
// time. Human output references the note by anchor hash only; the body and
// history stay available through JSON, recall, and git log.
#[test]
fn status_orders_context_and_preserves_late_note_updates() {
    let directory = repository();
    initialize(directory.path());
    ok(&git_flow(directory.path(), &["feature", "start", "chrono", "--no-fetch"]));
    let older = commit_at(directory.path(), Some(("older.txt", "older\n")), "older work", 1_800_000_100);
    let newer = commit_at(directory.path(), Some(("newer.txt", "newer\n")), "newer work", 1_800_000_200);
    let note = format!("# Planning\n\nEARLY-MARKER\n\n{}\n\nLATE-UPDATE-MARKER\n", "x".repeat(1_600));
    let added = git_flow_with_input(directory.path(), &["notes", "add", "--branch"], &note);
    assert!(added.status.success(), "notes add failed: {}", text(&added));

    let output = json(&ok(&git_flow(directory.path(), &["status", "--json"])));
    let commits = output["context"]["commits"]["entries"].as_array().expect("context commits");
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0]["id"], newer.as_str());
    assert_eq!(commits[0]["timestamp"], 1_800_000_200);
    assert_eq!(commits[1]["id"], older.as_str());
    let note = &output["context"]["note"];
    assert_eq!(note["truncated"], true);
    assert!(note["updated_at"].as_i64().is_some(), "note update time must be reported: {output}");
    let content = note["content"].as_str().expect("note content");
    assert!(content.contains("EARLY-MARKER"), "{content}");
    assert!(content.contains("LATE-UPDATE-MARKER"), "{content}");
    let human = ok(&git_flow(directory.path(), &["status"]));
    assert!(human.contains("Planning note: "), "human output references the note by hash: {human}");
    assert!(
        !human.contains("truncated"),
        "a note reference should not imply that its text was displayed incompletely: {human}"
    );
    assert!(human.contains("updated "), "{human}");
    assert!(!human.contains("EARLY-MARKER"), "note body belongs to JSON/recall: {human}");
    assert!(!human.contains("LATE-UPDATE-MARKER"), "note body belongs to JSON/recall: {human}");
    assert!(!human.contains("newer work"), "post-anchor history belongs to git log/JSON: {human}");
}

// Branch and worktree inventories are chronological too: topic lists and
// overview order by latest commit, while worktree listings expose and order by
// the latest commit in each checkout.
#[test]
fn branch_and_worktree_inventories_are_newest_first_with_timestamps() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "-q", "-b", "feature/older", "develop"]);
    commit_at(directory.path(), Some(("older.txt", "older\n")), "older topic work", 1_900_000_000);
    git(directory.path(), &["checkout", "-q", "develop"]);
    git(directory.path(), &["checkout", "-q", "-b", "feature/newer", "develop"]);
    commit_at(directory.path(), Some(("newer.txt", "newer\n")), "newer topic work", 2_000_000_000);
    git(directory.path(), &["checkout", "-q", "develop"]);

    let listing = ok(&git_flow(directory.path(), &["feature", "list"]));
    let rows = listing.lines().skip(1).collect::<Vec<_>>();
    assert_eq!(rows.len(), 2, "{listing}");
    assert!(rows[0].starts_with("  newer  2033-05-18T03:33:20Z"), "{listing}");
    assert!(rows[1].starts_with("  older  2030-03-17T17:46:40Z"), "{listing}");
    let overview = ok(&git_flow(directory.path(), &["overview"]));
    assert!(
        overview.find("feature/newer") < overview.find("feature/older"),
        "overview must order active topics newest-first: {overview}"
    );
    assert!(overview.contains("feature/newer (feature) 2033-05-18T03:33:20Z"), "{overview}");

    let worktree_root = tempfile::tempdir().expect("create worktree parent");
    let older_worktree = worktree_root.path().join("older");
    let newer_worktree = worktree_root.path().join("newer");
    git(directory.path(), &["worktree", "add", older_worktree.to_str().expect("UTF-8 path"), "feature/older"]);
    git(directory.path(), &["worktree", "add", newer_worktree.to_str().expect("UTF-8 path"), "feature/newer"]);

    let worktrees = ok(&git_flow(directory.path(), &["worktree", "list"]));
    let worktree_rows = worktrees.lines().collect::<Vec<_>>();
    assert_eq!(worktree_rows.len(), 2, "{worktrees}");
    assert!(worktree_rows[0].starts_with("feature/newer  2033-05-18T03:33:20Z"), "{worktrees}");
    assert!(worktree_rows[1].starts_with("feature/older  2030-03-17T17:46:40Z"), "{worktrees}");

    let agents = json(&ok(&git_flow(directory.path(), &["agents", "list", "--json"])));
    let observed = agents["worktrees"].as_array().expect("agents worktrees");
    let branches = observed.iter().map(|entry| entry["branch"].as_str().unwrap_or("")).collect::<Vec<_>>();
    assert_eq!(branches, ["feature/newer", "feature/older", "develop"], "{agents}");
    assert_eq!(observed[0]["last_commit_at"], 2_000_000_000);
    let human_agents = ok(&git_flow(directory.path(), &["agents", "list"]));
    assert!(human_agents.contains("last commit at 2033-05-18T03:33:20Z"), "{human_agents}");

    let status = json(&ok(&git_flow(directory.path(), &["status", "--json"])));
    let status_worktrees = status["worktrees"]["entries"].as_array().expect("status worktrees");
    let status_branches =
        status_worktrees.iter().map(|entry| entry["branch"].as_str().unwrap_or("")).collect::<Vec<_>>();
    assert_eq!(status_branches, ["feature/newer", "feature/older", "develop"], "{status}");
    assert_eq!(status_worktrees[0]["last_commit_at"], 2_000_000_000);
    let human = ok(&git_flow(directory.path(), &["status"]));
    assert!(human.contains("feature/newer"), "{human}");
    assert!(human.contains("2033-05-18T03:33:20Z"), "human worktrees keep explicit timestamps: {human}");
    assert!(human.contains("2030-03-17T17:46:40Z"), "human worktrees keep explicit timestamps: {human}");
    assert!(
        human.find("feature/newer").expect("newer worktree") < human.find("feature/older").expect("older worktree"),
        "human worktrees stay newest-first after the current one: {human}"
    );
}
