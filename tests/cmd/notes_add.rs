use std::path::Path;

use serde_json::Value;

use super::{
    notes_support::{combined, git_flow, revision},
    support::{git, git_flow_with_input, repository},
};

fn refs_notes(directory: &Path) -> String {
    String::from_utf8(git(directory, &["for-each-ref", "refs/notes"]).stdout).expect("for-each-ref output is UTF-8")
}

fn raw_note(directory: &Path, target: &str) -> Vec<u8> {
    let output = git_flow(directory, &["notes", "view", target, "--raw"]);
    assert!(output.status.success(), "notes view failed: {}", combined(&output));
    output.stdout
}

fn commit_anchor(directory: &Path, subject: &str) -> String {
    git(directory, &["commit", "--allow-empty", "-m", subject]);
    revision(directory, "HEAD")
}

fn create_branch_with_anchor(directory: &Path, branch: &str, subject: &str) -> String {
    git(directory, &["checkout", "-b", branch]);
    commit_anchor(directory, subject)
}

// Agents should be able to record structured reasoning without assembling
// `git notes` commands or Markdown labels themselves. Entries on a branch must
// resolve its note anchor, create or append to the note while preserving prior
// paragraphs, and remain readable as labelled evidence through the product's
// recall surface.
#[test]
fn structured_entries_create_append_and_recall_from_the_branch_anchor() {
    let directory = repository();
    let branch = "feature/notes-surface";
    let anchor =
        create_branch_with_anchor(directory.path(), branch, &format!("docs(git): note anchor for branch {branch}"));

    let decision = git_flow(
        directory.path(),
        &[
            "notes",
            "add",
            "--branch",
            "--kind",
            "decision",
            "--message",
            "Prefer the notes command over manual Git calls.",
        ],
    );
    assert!(decision.status.success(), "notes add failed: {}", combined(&decision));
    let output = String::from_utf8_lossy(&decision.stdout);
    assert!(output.contains(&anchor), "{output}");
    assert!(output.contains(branch), "{output}");
    assert_eq!(
        String::from_utf8(raw_note(directory.path(), &anchor)).expect("note is UTF-8"),
        "decision: Prefer the notes command over manual Git calls.\n"
    );

    let constraint = git_flow(
        directory.path(),
        &[
            "notes",
            "add",
            "--branch",
            "--kind",
            "constraint",
            "--message",
            "Writing notes stays local until an explicit push.",
        ],
    );
    assert!(constraint.status.success(), "second notes add failed: {}", combined(&constraint));
    assert_eq!(
        String::from_utf8(raw_note(directory.path(), &anchor)).expect("note is UTF-8"),
        "decision: Prefer the notes command over manual Git calls.\n\n\
         constraint: Writing notes stays local until an explicit push.\n"
    );

    let recalled = git_flow(directory.path(), &["recall", "--format", "json"]);
    assert!(recalled.status.success(), "recall failed: {}", combined(&recalled));
    let recalled: Value = serde_json::from_slice(&recalled.stdout).expect("recall output is JSON");
    assert_eq!(recalled["commits"][0]["id"], anchor);
    assert!(
        recalled["commits"][0]["matched_by"]
            .as_array()
            .expect("matched_by is an array")
            .contains(&Value::String("branch:anchor".to_owned()))
    );
    let evidence = recalled["commits"][0]["evidence"].as_array().expect("evidence is an array");
    assert!(
        evidence.iter().any(|item| {
            item["kind"] == "decision" && item["text"] == "decision: Prefer the notes command over manual Git calls."
        }),
        "{evidence:?}"
    );
    assert!(
        evidence.iter().any(|item| {
            item["kind"] == "constraint"
                && item["text"] == "constraint: Writing notes stays local until an explicit push."
        }),
        "{evidence:?}"
    );
}

// Arbitrary Markdown must be accepted from stdin without imposing a schema,
// target an explicit commit rather than HEAD, and append without rewriting
// the bytes already in the note. This keeps longer planning notes and open
// questions usable through the same command as structured entries.
#[test]
fn arbitrary_markdown_targets_explicit_commits_and_preserves_existing_content() {
    let directory = repository();
    let target = revision(directory.path(), "HEAD");
    git(directory.path(), &["commit", "--allow-empty", "-m", "second"]);

    let markdown = "# Preview imports\n\n## Open questions\n\nShould skipped settings explain why?";
    let added = git_flow_with_input(directory.path(), &["notes", "add", "--commit", &target], markdown);
    assert!(added.status.success(), "notes add from stdin failed: {}", combined(&added));
    assert!(String::from_utf8_lossy(&added.stdout).contains(&target));
    assert_eq!(raw_note(directory.path(), &target), markdown.as_bytes());

    let section = "## Expected behavior\n\nPreviewing leaves active settings untouched.\n";
    let appended = git_flow_with_input(directory.path(), &["notes", "add", "--commit", &target], section);
    assert!(appended.status.success(), "second notes add from stdin failed: {}", combined(&appended));
    assert_eq!(raw_note(directory.path(), &target), format!("{markdown}\n\n{section}").as_bytes());

    let head = git_flow(directory.path(), &["notes", "view", "HEAD", "--raw"]);
    assert!(!head.status.success(), "explicit commit target must not write HEAD: {}", combined(&head));
}

// Branch notes must work without `git flow init`, recognize legacy anchors
// that recall still accepts, and write through a linked worktree to the shared
// notes ref so notes authored in a worktree remain visible from the main checkout.
#[test]
fn branch_target_resolves_legacy_anchors_and_works_in_linked_worktrees() {
    let directory = repository();
    let legacy_anchor =
        create_branch_with_anchor(directory.path(), "legacy", "docs(note): branch legacy initial commit");
    let legacy = git_flow(
        directory.path(),
        &["notes", "add", "--branch", "--kind", "learned", "--message", "Legacy anchors remain writable."],
    );
    assert!(legacy.status.success(), "legacy anchor add failed: {}", combined(&legacy));
    assert_eq!(
        String::from_utf8(raw_note(directory.path(), &legacy_anchor)).expect("note is UTF-8"),
        "learned: Legacy anchors remain writable.\n"
    );

    let parent = tempfile::tempdir().expect("create worktree parent");
    let linked = parent.path().join("linked");
    git(
        directory.path(),
        &["worktree", "add", "-b", "linked-notes", linked.to_str().expect("UTF-8 worktree path"), "HEAD"],
    );
    let linked_anchor = commit_anchor(&linked, "docs(git): note anchor for branch linked-notes");
    let added = git_flow(
        &linked,
        &["notes", "add", "--branch", "--kind", "intent", "--message", "Record planning from worktrees."],
    );
    assert!(added.status.success(), "linked worktree add failed: {}", combined(&added));
    assert_eq!(
        String::from_utf8(raw_note(directory.path(), &linked_anchor)).expect("note is UTF-8"),
        "intent: Record planning from worktrees.\n"
    );
}

// Invalid requests must fail clearly before touching notes: target selection
// is required and exclusive, structured and Markdown input are distinct modes
// with non-empty content, and missing anchors or commits produce actionable
// errors rather than attaching a note to the wrong object or HEAD.
#[test]
fn add_rejects_invalid_requests_without_changing_notes() {
    let directory = repository();
    let before = refs_notes(directory.path());

    for args in [
        vec!["notes", "add"],
        vec!["notes", "add", "--branch", "--commit", "HEAD", "--kind", "decision", "--message", "x"],
        vec!["notes", "add", "--commit", "HEAD", "--kind", "decision"],
        vec!["notes", "add", "--commit", "HEAD", "--message", "x"],
        vec!["notes", "add", "--commit", "HEAD", "--kind", "unknown", "--message", "x"],
    ] {
        let output = git_flow(directory.path(), &args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {}", combined(&output));
        assert!(output.stdout.is_empty(), "{args:?}: {}", combined(&output));
        assert!(!output.stderr.is_empty(), "{args:?}: clap must explain the invalid arguments");
    }

    let empty_message =
        git_flow(directory.path(), &["notes", "add", "--commit", "HEAD", "--kind", "decision", "--message", "  "]);
    assert_eq!(empty_message.status.code(), Some(2), "{}", combined(&empty_message));
    assert!(combined(&empty_message).contains("cannot be empty"), "{}", combined(&empty_message));

    let empty_stdin = git_flow_with_input(directory.path(), &["notes", "add", "--commit", "HEAD"], " \n");
    assert_eq!(empty_stdin.status.code(), Some(2), "{}", combined(&empty_stdin));
    assert!(combined(&empty_stdin).contains("cannot be empty"), "{}", combined(&empty_stdin));

    let missing_commit = git_flow(
        directory.path(),
        &["notes", "add", "--commit", "does-not-exist", "--kind", "learned", "--message", "x"],
    );
    assert!(!missing_commit.status.success(), "{}", combined(&missing_commit));
    assert!(missing_commit.stdout.is_empty());
    assert!(!missing_commit.stderr.is_empty());

    let missing_anchor =
        git_flow(directory.path(), &["notes", "add", "--branch", "--kind", "decision", "--message", "x"]);
    assert_eq!(missing_anchor.status.code(), Some(2), "{}", combined(&missing_anchor));
    let text = combined(&missing_anchor);
    assert!(text.contains("no note anchor found"), "{text}");
    assert!(text.contains("--commit"), "{text}");

    git(directory.path(), &["checkout", "--detach", "HEAD"]);
    let detached = git_flow(directory.path(), &["notes", "add", "--branch", "--kind", "decision", "--message", "x"]);
    assert_eq!(detached.status.code(), Some(2), "{}", combined(&detached));
    assert!(combined(&detached).contains("--commit"), "{}", combined(&detached));

    assert_eq!(refs_notes(directory.path()), before);
}

// The add command is part of the discoverable notes surface and must document
// both target selectors, structured kinds, and Markdown-on-stdin behavior in
// its help output so agents can use it without guessing flag combinations.
#[test]
fn add_help_documents_targets_structured_entries_and_markdown_input() {
    let directory = repository();
    let help = git_flow(directory.path(), &["notes", "add", "--help"]);
    assert!(help.status.success(), "{}", combined(&help));
    let text = String::from_utf8_lossy(&help.stdout);
    for expected in [
        "--branch",
        "--commit",
        "--kind",
        "--message",
        "intent",
        "decision",
        "rejected",
        "constraint",
        "learned",
        "Markdown",
        "stdin",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in help:\n{text}");
    }
}
