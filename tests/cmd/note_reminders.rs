use super::{
    notes_support::{HARNESS_MARKERS, combined, set_note_content},
    support::{git, git_flow, initialize, repository},
};
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn git_with_env(directory: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new("git");
    command.args(args).current_dir(directory);
    for (key, _) in env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG") || HARNESS_MARKERS.iter().any(|marker| key == *marker) {
            command.env_remove(key.as_ref());
        }
    }
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run git command")
}

fn commit_with_marker(directory: &Path, file: &str, message: &str, envs: &[(&str, &str)]) -> Output {
    fs::write(directory.join(file), format!("{message}\n")).expect("write commit change");
    git(directory, &["add", file]);
    git_with_env(directory, &["commit", "-m", message], envs)
}

fn short(revision: &str) -> &str {
    &revision[..revision.len().min(7)]
}

fn revision(directory: &Path, revision: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["rev-parse", revision]).stdout).trim().to_owned()
}

// Starting a topic with an anchor reminds the caller about the planning note.
// Finishing while that anchor still has no note (or only whitespace) reminds
// them to update it. The reminder names the anchor so the caller can locate
// the note, and it never blocks either workflow.
#[test]
fn start_and_finish_remind_about_the_branch_note_anchor() {
    let directory = repository();
    initialize(directory.path());

    let started = git_flow(directory.path(), &["feature", "start", "example", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    let anchor = revision(directory.path(), "feature/example");
    let start_output = combined(&started);
    assert!(start_output.contains("Note reminder:"), "{start_output}");
    assert!(start_output.contains("feature/example"), "{start_output}");
    assert!(start_output.contains(short(&anchor)), "{start_output}");

    fs::write(directory.path().join("change.txt"), "change\n").expect("write feature change");
    git(directory.path(), &["add", "change.txt"]);
    git(directory.path(), &["commit", "-m", "feature change"]);

    let finished = git_flow(directory.path(), &["feature", "finish", "example", "--no-fetch"]);
    assert!(finished.status.success(), "finish failed: {}", String::from_utf8_lossy(&finished.stderr));
    let finish_output = combined(&finished);
    assert!(finish_output.contains("Note reminder:"), "{finish_output}");
    assert!(finish_output.contains("empty planning note"), "{finish_output}");
    assert!(finish_output.contains("feature/example"), "{finish_output}");
    assert!(finish_output.contains(short(&anchor)), "{finish_output}");
}

// Note reminders follow the same anchor-selection rules as note creation:
// explicit overrides, the global switch, and the default fix/release exemptions
// decide whether there is an anchor to remind anyone about.
#[test]
fn reminders_follow_note_anchor_selection() {
    for (scenario, branch_type, name, config, flags, expected) in [
        ("default topic", "feature", "example", None, &[][..], true),
        ("explicit --no-note", "feature", "example", None, &["--no-note"][..], false),
        ("default fix exemption", "fix", "login", None, &[][..], false),
        ("default release exemption", "release", "1.0.0", None, &[][..], false),
        ("global notes disabled", "feature", "example", Some(("gitflow.notes.enabled", "false")), &[][..], false),
        (
            "explicit --note over disabled",
            "feature",
            "example",
            Some(("gitflow.notes.enabled", "false")),
            &["--note"][..],
            true,
        ),
    ] {
        let directory = repository();
        initialize(directory.path());
        if let Some((key, value)) = config {
            git(directory.path(), &["config", key, value]);
        }
        let mut arguments = vec![branch_type, "start", name, "--no-fetch"];
        arguments.extend_from_slice(flags);
        let started = git_flow(directory.path(), &arguments);
        assert!(started.status.success(), "{scenario}: start failed: {}", String::from_utf8_lossy(&started.stderr));
        let output = combined(&started);
        assert_eq!(output.contains("Note reminder:"), expected, "{scenario}: {output}");
    }
}

// Starting in a linked worktree creates the anchor there. Its reminder must
// still name the branch's anchor commit, not the repository's original tip.
#[test]
fn worktree_start_reminder_names_the_new_anchor() {
    let directory = repository();
    initialize(directory.path());

    let started = git_flow(directory.path(), &["feature", "start", "example", "--worktree", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    let worktree = directory.path().join(".worktrees/feature/example");
    let anchor = revision(&worktree, "HEAD");
    let output = combined(&started);
    assert!(output.contains("Note reminder:"), "{output}");
    assert!(output.contains(short(&anchor)), "{output}");
}

// Finishing a branch that never had an anchor must stay quiet; otherwise every
// exempt topic would print a reminder for a note it cannot have.
#[test]
fn finish_omits_reminder_without_a_note_anchor() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(directory.path(), &["feature", "start", "example", "--no-note", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    fs::write(directory.path().join("change.txt"), "change\n").expect("write feature change");
    git(directory.path(), &["add", "change.txt"]);
    git(directory.path(), &["commit", "-m", "feature change"]);

    let finished = git_flow(directory.path(), &["feature", "finish", "example", "--no-fetch"]);
    assert!(finished.status.success(), "finish failed: {}", String::from_utf8_lossy(&finished.stderr));
    let output = combined(&finished);
    assert!(!output.contains("Note reminder:"), "{output}");
}

// Finish should only ask for attention when the anchor note is missing or
// empty. Populated planning notes and review-only notes are both legitimate
// records and must not trigger the reminder again.
#[test]
fn finish_reminds_only_when_the_anchor_note_is_empty() {
    for (case, note, expected) in [
        ("whitespace note", "   \n", true),
        ("planning note", "# Planning\n\nintent: Preserve branch context.\n", false),
        (
            "review note",
            "<!-- git-flow:review -->\n## Review\n\nReviewed commit: abc\nRecorded: 2026-01-01T00:00:00Z\n\n## Findings\n\nNo issues.",
            false,
        ),
    ] {
        let directory = repository();
        initialize(directory.path());
        let started = git_flow(directory.path(), &["feature", "start", "example", "--no-fetch"]);
        assert!(started.status.success(), "{case}: start failed: {}", String::from_utf8_lossy(&started.stderr));
        let anchor = revision(directory.path(), "HEAD");
        set_note_content(directory.path(), None, &anchor, note);
        fs::write(directory.path().join("change.txt"), "change\n").expect("write feature change");
        git(directory.path(), &["add", "change.txt"]);
        git(directory.path(), &["commit", "-m", "feature change"]);

        let finished = git_flow(directory.path(), &["feature", "finish", "example", "--no-fetch"]);
        assert!(finished.status.success(), "{case}: finish failed: {}", String::from_utf8_lossy(&finished.stderr));
        let output = combined(&finished);
        assert_eq!(output.contains("Note reminder:"), expected, "{case}: {output}");
        if expected {
            assert!(output.contains("empty planning note"), "{case}: {output}");
            assert!(output.contains(short(&anchor)), "{case}: {output}");
        }
    }
}

// An ordinary commit from a recognized agent harness reminds the caller about
// the branch's existing planning note without changing the commit or the note.
// A commit without a harness marker stays quiet so human Git use is unchanged.
#[test]
fn commit_hook_reminds_known_agents_to_update_existing_branch_note() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(directory.path(), &["feature", "start", "example", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    let anchor = revision(directory.path(), "HEAD");
    let original_note = "# Example\n\nintent: Keep the branch note current.\n";
    git(directory.path(), &["notes", "--ref=refs/notes/commits", "add", "-m", original_note, &anchor]);

    let human = commit_with_marker(directory.path(), "human.txt", "human change", &[]);
    assert!(human.status.success(), "human commit failed: {}", String::from_utf8_lossy(&human.stderr));
    assert!(!combined(&human).contains("Note reminder:"), "{}", combined(&human));

    let empty_marker = commit_with_marker(directory.path(), "empty.txt", "empty marker", &[("OPENCODE", "")]);
    assert!(
        empty_marker.status.success(),
        "empty-marker commit failed: {}",
        String::from_utf8_lossy(&empty_marker.stderr)
    );
    assert!(!combined(&empty_marker).contains("Note reminder:"), "{}", combined(&empty_marker));

    for (file, marker, value) in [
        ("opencode.txt", "OPENCODE", "1"),
        ("opencode-session.txt", "OPENCODE_SESSION_ID", "ses_test"),
        ("claude-session.txt", "CLAUDE_CODE_SESSION_ID", "ses_test"),
    ] {
        let committed = commit_with_marker(directory.path(), file, "agent change", &[(marker, value)]);
        assert!(committed.status.success(), "{marker}: commit failed: {}", String::from_utf8_lossy(&committed.stderr));
        let output = combined(&committed);
        assert!(output.contains("Note reminder:"), "{marker}: {output}");
        assert!(output.contains("feature/example"), "{marker}: {output}");
        assert!(output.contains(short(&anchor)), "{marker}: {output}");
    }

    let message = String::from_utf8_lossy(&git(directory.path(), &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert_eq!(message.trim(), "agent change");
    let stored =
        String::from_utf8_lossy(&git(directory.path(), &["notes", "--ref=refs/notes/commits", "show", &anchor]).stdout)
            .into_owned();
    assert_eq!(stored, original_note);
}

// The commit reminder is tied to an existing note on a topic anchor. Branches
// without an anchor, anchors without a note (including whitespace-only notes),
// and base branches must not produce reminders.
#[test]
fn commit_hook_requires_an_existing_note_on_a_topic_anchor() {
    let cases = ["anchor without note", "whitespace note", "no anchor", "base branch"];
    for case in cases {
        let directory = repository();
        initialize(directory.path());
        if case == "base branch" {
            git(directory.path(), &["checkout", "develop"]);
            git(directory.path(), &["notes", "--ref=refs/notes/commits", "add", "-m", "note", "HEAD"]);
        } else {
            let mut arguments = vec!["feature", "start", "example", "--no-fetch"];
            if case == "no anchor" {
                arguments.push("--no-note");
            }
            let started = git_flow(directory.path(), &arguments);
            assert!(started.status.success(), "{case}: start failed: {}", String::from_utf8_lossy(&started.stderr));
            if case == "whitespace note" {
                git(directory.path(), &["notes", "--ref=refs/notes/commits", "add", "-m", "   ", "HEAD"]);
            } else if case == "no anchor" {
                git(directory.path(), &["notes", "--ref=refs/notes/commits", "add", "-m", "not an anchor", "HEAD"]);
            }
        }
        let committed = commit_with_marker(directory.path(), "change.txt", "change", &[("OPENCODE", "1")]);
        assert!(committed.status.success(), "{case}: commit failed: {}", String::from_utf8_lossy(&committed.stderr));
        let output = combined(&committed);
        assert!(!output.contains("Note reminder:"), "{case}: {output}");
    }
}

// The shared commit-msg wrapper must keep a repository's existing hook in the
// chain while also delivering the note reminder from a linked worktree.
#[cfg(unix)]
#[test]
fn init_hook_preserves_existing_commit_msg_and_reminds_from_worktree() {
    use std::os::unix::fs::PermissionsExt;

    let directory = repository();
    let existing_hook = directory.path().join(".git/hooks/commit-msg");
    fs::create_dir_all(existing_hook.parent().expect("hooks directory")).expect("create hooks directory");
    fs::write(&existing_hook, "#!/bin/sh\nprintf '\\nExisting-Hook: ran\\n' >> \"$1\"\n").expect("write hook");
    let mut permissions = fs::metadata(&existing_hook).expect("inspect hook").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&existing_hook, permissions).expect("make hook executable");
    initialize(directory.path());

    let started = git_flow(directory.path(), &["feature", "start", "example", "--worktree", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    let worktree = directory.path().join(".worktrees/feature/example");
    let anchor = revision(&worktree, "HEAD");
    git(directory.path(), &["notes", "--ref=refs/notes/commits", "add", "-m", "branch context", &anchor]);

    let committed = commit_with_marker(&worktree, "change.txt", "agent change", &[("OPENCODE_SESSION_ID", "ses_test")]);
    assert!(committed.status.success(), "commit failed: {}", String::from_utf8_lossy(&committed.stderr));
    let output = combined(&committed);
    assert!(output.contains("Note reminder:"), "{output}");
    assert!(output.contains(short(&anchor)), "{output}");
    let message = String::from_utf8_lossy(&git(&worktree, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(message.contains("Existing-Hook: ran"), "{message}");
}
