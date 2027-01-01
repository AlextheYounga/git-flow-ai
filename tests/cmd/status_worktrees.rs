use std::fs;

use unicode_width::UnicodeWidthStr;

use super::support::{git, git_flow, git_flow_with_env, initialize, repository};

// A status briefing must make parallel work visible even in a narrow
// terminal. This scenario uses two real checkouts, a dirty worktree, and
// registration reports that must not be mistaken for current activity. The
// markers, diff statistics, and detected recent activity distinguish observed
// Git state from registration history, while JSON must not depend on width.
#[test]
fn status_keeps_worktrees_and_detected_activity_readable_at_small_widths() {
    let directory = repository();
    let repo = directory.path();
    initialize(repo);
    assert!(git_flow(repo, &["feature", "start", "display", "--no-fetch"]).status.success());
    assert!(
        git_flow(repo, &["notes", "add", "--branch", "--kind", "intent", "--message", "Make worktrees readable"])
            .status
            .success()
    );
    assert!(
        git_flow(repo, &["feature", "start", "parallel", "--worktree", "--no-fetch", "--no-note"]).status.success()
    );
    let worktree = repo.join(".worktrees/feature/parallel");
    let register = git_flow(
        &worktree,
        &[
            "agents",
            "register",
            "--name",
            "Review agent",
            "--task",
            "Review coordination",
            "--model",
            "provider/review-model",
        ],
    );
    assert!(register.status.success(), "registration failed: {}", String::from_utf8_lossy(&register.stderr));
    git(&worktree, &["checkout", "-b", "feature/reassigned"]);
    fs::write(worktree.join("README.md"), "changed\n").expect("modify tracked file");
    fs::write(worktree.join("new.txt"), "untracked\n").expect("create untracked file");
    let old_location = repo.join("old-worktree");
    let unattached = git_flow(
        repo,
        &[
            "agents",
            "register",
            "--name",
            "Unattached agent",
            "--task",
            "Previous work",
            "--model",
            "provider/other-model",
            "--location",
            old_location.to_str().expect("worktree path is UTF-8"),
        ],
    );
    assert!(unattached.status.success(), "registration failed: {}", String::from_utf8_lossy(&unattached.stderr));

    let mut json_at_width = Vec::new();
    for width in ["48", "80"] {
        let output = git_flow_with_env(repo, &["status"], &[("COLUMNS", width)]);
        assert!(output.status.success(), "status failed: {}", String::from_utf8_lossy(&output.stderr));
        let human = String::from_utf8(output.stdout).expect("human status is UTF-8");
        let limit = width.parse::<usize>().expect("valid width");
        assert!(
            human.lines().all(|line| UnicodeWidthStr::width(line) <= limit),
            "status exceeds {width} terminal cells:\n{human}"
        );
        assert!(human.contains("● feature/display"), "current worktree should be identifiable:\n{human}");
        let other = human.split("○ feature/reassigned").nth(1).expect("other worktree with its marker");
        let compact = other.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(compact.contains("⇣1 +1 -1 ?"), "tracked and untracked work should be visible:\n{human}");
        assert!(compact.contains("recent activity:"), "recent worktree activity should be visible:\n{human}");
        assert!(!compact.contains("Review agent"), "registration names must not appear as current activity:\n{human}");
        assert!(
            !compact.contains("provider/review-model"),
            "registered models must not appear as detected activity:\n{human}"
        );
        assert!(
            !compact.contains("Participant without a matching worktree"),
            "orphan registration reports must not clutter status:\n{human}"
        );
        assert!(!compact.contains("Unattached agent"), "unattached reports belong in agents history only:\n{human}");
        assert!(
            human.lines().any(|line| line.contains("updated") && line.contains('T') && line.contains('Z')),
            "the planning note update should stay readable with its timestamp:\n{human}"
        );

        let json = git_flow_with_env(repo, &["status", "--json"], &[("COLUMNS", width)]);
        assert!(json.status.success(), "JSON status failed: {}", String::from_utf8_lossy(&json.stderr));
        json_at_width.push(serde_json::from_slice::<serde_json::Value>(&json.stdout).expect("valid JSON"));
    }
    assert_eq!(json_at_width[0], json_at_width[1], "terminal width must not change structured status");
    for entry in json_at_width[0]["worktrees"]["entries"].as_array().expect("worktree entries") {
        assert!(entry.get("reported_participant_ids").is_none(), "legacy registration nesting must be gone: {entry}");
        assert!(
            entry.get("agents").is_none_or(|agents| agents.as_array().is_some_and(Vec::is_empty)),
            "registrations alone must not create detected agents: {entry}"
        );
    }
}

// Skill drift matters because the agent may be following different workflow
// guidance, but a healthy installation elsewhere is not a problem. Install
// real skills in an isolated home and worktree, then alter one local skill to
// verify status identifies the difference without listing healthy skills.
#[test]
fn status_highlights_differing_skills_without_healthy_scope_noise() {
    let directory = repository();
    let home = tempfile::tempdir().expect("isolated home");
    let env = [("HOME", home.path().to_str().expect("home path is UTF-8"))];
    let repo = directory.path();
    assert!(git_flow_with_env(repo, &["init", "--defaults"], &env).status.success());
    assert!(git_flow_with_env(repo, &["skills", "add", "--local"], &env).status.success());
    fs::write(repo.join(".agents/skills/git-flow/SKILL.md"), "different skill\n").expect("alter local skill");

    let output = git_flow_with_env(repo, &["status"], &env);
    assert!(output.status.success(), "status failed: {}", String::from_utf8_lossy(&output.stderr));
    let human = String::from_utf8(output.stdout).expect("human status is UTF-8");
    assert!(human.contains("git-flow differs"), "drifted skill must be visible:\n{human}");
    assert!(!human.contains("contextual-commits current"), "healthy skills should not obscure drift:\n{human}");
    assert!(!human.contains("global current"), "healthy scopes should not obscure drift:\n{human}");
}
