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

fn assert_recorded_timestamp(line: &str) {
    let timestamp = line.strip_prefix("Recorded: ").expect("recorded line has its label");
    assert_eq!(timestamp.len(), 20, "recorded timestamp must be RFC 3339 UTC: {timestamp}");
    let bytes = timestamp.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        let expected = match index {
            4 | 7 => b'-',
            10 => b'T',
            13 | 16 => b':',
            19 => b'Z',
            _ => continue,
        };
        assert_eq!(*byte, expected, "unexpected timestamp separator in {timestamp}");
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 7 | 10 | 13 | 16 | 19) {
            continue;
        }
        assert!(byte.is_ascii_digit(), "unexpected character in timestamp {timestamp}");
    }
}

// Review records belong on the anchor alongside planning notes but must remain
// distinct dated records tied to the revision actually reviewed. Multiple
// reviews accumulate without rewriting earlier planning content or reviews,
// and the reviewed revision defaults to HEAD rather than to the anchor.
#[test]
fn review_records_accumulate_on_branch_anchors_with_the_reviewed_commit() {
    let directory = repository();
    let branch = "feature/review-notes";
    git(directory.path(), &["checkout", "-b", branch]);
    git(directory.path(), &["commit", "--allow-empty", "-m", &format!("docs(git): note anchor for branch {branch}")]);
    let anchor = revision(directory.path(), "HEAD");
    let planning = git_flow(
        directory.path(),
        &["notes", "add", "--branch", "--kind", "decision", "--message", "Keep previews non-destructive."],
    );
    assert!(planning.status.success(), "planning note failed: {}", combined(&planning));

    git(directory.path(), &["commit", "--allow-empty", "-m", "feat: change preview behavior"]);
    let reviewed = revision(directory.path(), "HEAD");
    let finding = "## Findings\n\n- Preview can leave stale values.\n\nintent: Review findings are not planning intent.\n\n## Scope\n\nReviewed the preview path.";
    let first = git_flow_with_input(directory.path(), &["notes", "review", "--branch"], finding);
    assert!(first.status.success(), "review failed: {}", combined(&first));
    let first_output = String::from_utf8_lossy(&first.stdout);
    assert!(first_output.contains(&anchor), "{first_output}");
    assert!(first_output.contains(branch), "{first_output}");
    assert!(first_output.contains(&reviewed), "{first_output}");

    let first_note = String::from_utf8(raw_note(directory.path(), &anchor)).expect("note is UTF-8");
    assert!(
        first_note.starts_with("decision: Keep previews non-destructive.\n\n<!-- git-flow:review -->\n## Review\n\n"),
        "{first_note}"
    );
    assert!(first_note.contains(&format!("Reviewed commit: {reviewed}\nRecorded: ")), "{first_note}");
    let recorded_line = first_note.lines().find(|line| line.starts_with("Recorded: ")).expect("recorded line");
    assert_recorded_timestamp(recorded_line);
    assert!(first_note.ends_with(&format!("\n\n{finding}")), "{first_note}");

    git(directory.path(), &["commit", "--allow-empty", "-m", "feat: later unrelated work"]);
    let later = "## Findings\n\nNo blocking issues in the earlier revision.";
    let second =
        git_flow_with_input(directory.path(), &["notes", "review", "--branch", "--reviewed", &reviewed], later);
    assert!(second.status.success(), "second review failed: {}", combined(&second));

    let second_note = String::from_utf8(raw_note(directory.path(), &anchor)).expect("note is UTF-8");
    assert!(second_note.starts_with(&first_note), "existing note content must be preserved verbatim");
    assert_eq!(second_note.matches("<!-- git-flow:review -->").count(), 2, "{second_note}");
    assert!(second_note.contains(&format!("Reviewed commit: {reviewed}")), "{second_note}");
    assert!(second_note.ends_with(later), "{second_note}");
}

// Reviews attached to explicit commits and branch anchors must be readable by
// both note inspection and recall. Recall has to label review content as its
// own source so finding paragraphs such as `intent:` or `decision:` cannot be
// mistaken for settled branch reasoning, while search still finds the record.
#[test]
fn recall_separates_review_evidence_from_planning_notes_and_search_finds_it() {
    let directory = repository();
    git(directory.path(), &["commit", "--allow-empty", "-m", "docs(git): note anchor for branch main"]);
    let anchor = revision(directory.path(), "HEAD");
    let planning = git_flow(
        directory.path(),
        &["notes", "add", "--branch", "--kind", "decision", "--message", "Keep review findings separate."],
    );
    assert!(planning.status.success(), "planning note failed: {}", combined(&planning));
    let finding =
        "## Findings\n\nintent: This review finding must not become branch intent.\n\n- Verify the edge case.";
    let review = git_flow_with_input(directory.path(), &["notes", "review", "--branch"], finding);
    assert!(review.status.success(), "review failed: {}", combined(&review));

    let recalled = git_flow(directory.path(), &["recall", "--format", "json"]);
    assert!(recalled.status.success(), "recall failed: {}", combined(&recalled));
    let recalled: Value = serde_json::from_slice(&recalled.stdout).expect("recall output is JSON");
    assert_eq!(recalled["commits"][0]["id"], anchor);
    let evidence = recalled["commits"][0]["evidence"].as_array().expect("evidence is an array");
    assert!(
        evidence.iter().any(|item| {
            item["source"] == "note"
                && item["kind"] == "decision"
                && item["text"] == "decision: Keep review findings separate."
        }),
        "{evidence:?}"
    );
    assert!(
        evidence.iter().any(|item| {
            item["source"] == "review"
                && item["kind"].is_null()
                && item["text"].as_str().is_some_and(|text| text.contains(finding))
        }),
        "{evidence:?}"
    );
    assert!(
        !evidence
            .iter()
            .any(|item| item["kind"] == "intent" && item["text"].as_str().is_some_and(|text| text.contains("finding"))),
        "review findings must not be parsed as planning kinds: {evidence:?}"
    );

    let filtered = git_flow(directory.path(), &["recall", "--kind", "intent", "--format", "json"]);
    assert!(filtered.status.success(), "filtered recall failed: {}", combined(&filtered));
    let filtered: Value = serde_json::from_slice(&filtered.stdout).expect("filtered recall output is JSON");
    assert!(filtered["commits"].as_array().expect("commits is an array").is_empty(), "{filtered}");

    let searched = git_flow(directory.path(), &["recall", "--search", "edge case", "--format", "json"]);
    assert!(searched.status.success(), "searched recall failed: {}", combined(&searched));
    let searched: Value = serde_json::from_slice(&searched.stdout).expect("searched recall output is JSON");
    assert_eq!(searched["commits"][0]["id"], anchor);
    assert!(
        searched["commits"][0]["evidence"]
            .as_array()
            .expect("evidence is an array")
            .iter()
            .any(|item| item["source"] == "review"),
        "{searched}"
    );

    let full = git_flow(directory.path(), &["recall", "--commit", &anchor, "--full", "--format", "json"]);
    assert!(full.status.success(), "full recall failed: {}", combined(&full));
    let full: Value = serde_json::from_slice(&full.stdout).expect("full recall output is JSON");
    assert!(
        full["commits"][0]["evidence"]
            .as_array()
            .expect("evidence is an array")
            .iter()
            .any(|item| item["source"] == "note" && item["text"].as_str().is_some_and(|text| text.contains(finding))),
        "full recall must still return the complete note: {full}"
    );
}

// An explicit review target must not write HEAD, and a review-only note must
// remain identifiable in the notes list instead of being titled by its
// structural marker.
#[test]
fn explicit_commit_reviews_do_not_target_head_and_list_as_review() {
    let directory = repository();
    let target = revision(directory.path(), "HEAD");
    git(directory.path(), &["commit", "--allow-empty", "-m", "later work"]);

    let body = "## Findings\n\nNo issues found.";
    let review =
        git_flow_with_input(directory.path(), &["notes", "review", "--commit", &target, "--reviewed", &target], body);
    assert!(review.status.success(), "review failed: {}", combined(&review));
    let note = String::from_utf8(raw_note(directory.path(), &target)).expect("note is UTF-8");
    assert!(note.starts_with("<!-- git-flow:review -->\n## Review\n\n"), "{note}");
    assert!(note.contains(&format!("Reviewed commit: {target}\n")), "{note}");

    let head = git_flow(directory.path(), &["notes", "view", "HEAD", "--raw"]);
    assert!(!head.status.success(), "explicit target must not write HEAD: {}", combined(&head));
    let listing = git_flow(directory.path(), &["notes", "list", "--plain"]);
    assert!(listing.status.success(), "list failed: {}", combined(&listing));
    let listing = String::from_utf8_lossy(&listing.stdout);
    assert!(
        listing.lines().any(|line| line.starts_with(&format!("{}  ", &target[..7])) && line.ends_with("  Review")),
        "{listing}"
    );
}

// Invalid review requests must fail before modifying notes: targets are
// required and exclusive, review bodies must be non-empty and cannot inject
// structural markers, missing anchors and revisions must be reported clearly,
// and the command must be discoverable through its help text.
#[test]
fn review_rejects_invalid_requests_without_changing_notes_and_documents_its_surface() {
    let directory = repository();
    let before = refs_notes(directory.path());

    for args in [vec!["notes", "review"], vec!["notes", "review", "--branch", "--commit", "HEAD"]] {
        let output = git_flow_with_input(directory.path(), &args, "## Findings\n\nValid body.");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {}", combined(&output));
        assert!(!output.stderr.is_empty(), "{args:?}: clap must explain the invalid arguments");
    }

    let empty = git_flow_with_input(directory.path(), &["notes", "review", "--commit", "HEAD"], " \n");
    assert_eq!(empty.status.code(), Some(2), "{}", combined(&empty));
    assert!(combined(&empty).contains("cannot be empty"), "{}", combined(&empty));

    let marker = git_flow_with_input(
        directory.path(),
        &["notes", "review", "--commit", "HEAD"],
        "## Findings\n\n<!-- git-flow:review -->\n\nInjected boundary.",
    );
    assert_eq!(marker.status.code(), Some(2), "{}", combined(&marker));
    assert!(combined(&marker).contains("reserved"), "{}", combined(&marker));

    let missing_anchor =
        git_flow_with_input(directory.path(), &["notes", "review", "--branch"], "## Findings\n\nBody.");
    assert_eq!(missing_anchor.status.code(), Some(2), "{}", combined(&missing_anchor));
    assert!(combined(&missing_anchor).contains("no note anchor found"), "{}", combined(&missing_anchor));

    let missing_target = git_flow_with_input(
        directory.path(),
        &["notes", "review", "--commit", "does-not-exist"],
        "## Findings\n\nBody.",
    );
    assert!(!missing_target.status.success(), "{}", combined(&missing_target));

    let missing_reviewed = git_flow_with_input(
        directory.path(),
        &["notes", "review", "--commit", "HEAD", "--reviewed", "does-not-exist"],
        "## Findings\n\nBody.",
    );
    assert!(!missing_reviewed.status.success(), "{}", combined(&missing_reviewed));

    let help = git_flow(directory.path(), &["notes", "review", "--help"]);
    assert!(help.status.success(), "{}", combined(&help));
    let help_text = String::from_utf8_lossy(&help.stdout);
    for expected in ["--branch", "--commit", "--reviewed", "Markdown", "stdin"] {
        assert!(help_text.contains(expected), "missing {expected:?} in help:\n{help_text}");
    }
    assert_eq!(refs_notes(directory.path()), before, "invalid requests must not change notes");
}
