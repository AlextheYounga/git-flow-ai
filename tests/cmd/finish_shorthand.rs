use super::{
    finish_push_support::{
        branch_matches_remote, create_topic_commit, setup_single_track_with_remote,
    },
    integrate_support::{branch_tip, commit_on, output_text, setup},
    support::{branch_exists, git, git_flow, git_flow_with_input},
};

// The top-level finish shorthand must infer the current topic type and forward
// publication flags to the same finish workflow; remote refs show that `--push`
// was honored rather than merely accepted by the parser.
#[test]
fn finish_shorthand_forwards_push_flag() {
    let (directory, _remote) = setup_single_track_with_remote();
    create_topic_commit(
        directory.path(),
        "feature",
        "login",
        "login.txt",
        "login content\n",
    );

    let finished = git_flow(directory.path(), &["finish", "--push", "--no-fetch"]);
    let output = output_text(&finished);

    assert!(
        finished.status.success(),
        "shorthand finish with push failed: {output}"
    );
    assert!(branch_matches_remote(directory.path(), "main"));
    assert!(output.contains("Pushing to remote 'origin'..."));
    assert!(output.contains("  main -> origin/main"));
    assert!(!branch_exists(directory.path(), "feature/login"));
}

// The shorthand uses the configured topic prefix when identifying the current
// branch, so custom prefixes remain usable without an explicit topic command.
#[test]
fn finish_shorthand_detects_custom_topic_prefix() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.prefix", "feat/"],
    );
    let started = git_flow(
        directory.path(),
        &["feature", "start", "custom-prefix", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "custom-prefix topic start failed: {}",
        output_text(&started)
    );
    let topic_tip = commit_on(
        directory.path(),
        "feat/custom-prefix",
        "custom-prefix.txt",
        "custom prefix content\n",
        "Add custom prefix content",
    );

    let finished = git_flow(directory.path(), &["finish", "--notag", "--no-fetch"]);

    assert!(
        finished.status.success(),
        "custom-prefix shorthand finish failed: {}",
        output_text(&finished)
    );
    assert_eq!(branch_tip(directory.path(), "develop"), topic_tip);
    assert!(!branch_exists(directory.path(), "feat/custom-prefix"));
}

// Shorthand finish exposes the same retention and tag controls as typed finish:
// the integrated work lands on the parent while `--keep` retains the topic ref
// and `--notag` prevents an unrelated release tag from being created.
#[test]
fn finish_shorthand_forwards_keep_and_notag_flags() {
    let directory = setup();
    create_topic_commit(
        directory.path(),
        "feature",
        "kept",
        "kept.txt",
        "kept content\n",
    );

    let finished = git_flow(
        directory.path(),
        &["finish", "--keep", "--notag", "--no-fetch"],
    );

    assert!(
        finished.status.success(),
        "shorthand finish with retention options failed: {}",
        output_text(&finished)
    );
    assert!(branch_exists(directory.path(), "feature/kept"));
    assert!(
        git(directory.path(), &["show", "develop:kept.txt"])
            .status
            .success()
    );
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["tag", "--list"]).stdout)
            .trim()
            .is_empty()
    );
}

// Finishing from a base branch is rejected as a topic-detection error rather
// than being misrouted to a configured topic type.
#[test]
fn finish_shorthand_rejects_non_topic_current_branch() {
    let directory = setup();

    let finished = git_flow(directory.path(), &["finish", "--no-fetch"]);
    let output = output_text(&finished);

    assert!(!finished.status.success());
    assert!(output.contains("not a valid topic branch"), "{output}");
}

// Initialization is checked before branch inference, so an uninitialized
// repository reports the actionable setup error even when its current branch
// happens to use a default topic prefix.
#[test]
fn finish_shorthand_requires_initialization_before_detecting_branch_type() {
    let directory = super::support::repository();
    git(
        directory.path(),
        &["checkout", "-b", "feature/uninitialized"],
    );

    let finished = git_flow(directory.path(), &["finish"]);
    let output = output_text(&finished);

    assert!(!finished.status.success());
    assert!(output.contains("git flow is not initialized"), "{output}");
    assert!(!output.contains("not a valid topic branch"), "{output}");
}

// When configured prefixes overlap, shorthand finish does not guess which
// lifecycle to run; declining the explicit-command prompt leaves the branch
// and checkout unchanged.
#[test]
fn finish_shorthand_cancels_when_topic_type_is_ambiguous() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.prefix", "feat/"],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.hotfix.prefix", "feat/"],
    );
    git(directory.path(), &["checkout", "-b", "feat/ambiguous"]);

    let finished = git_flow_with_input(directory.path(), &["finish"], "n\n");
    let output = output_text(&finished);

    assert!(!finished.status.success());
    assert!(output.contains("Ambiguous branch"), "{output}");
    assert!(output.contains("operation cancelled"), "{output}");
    assert!(branch_exists(directory.path(), "feat/ambiguous"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "feat/ambiguous"
    );
}

// The shorthand preserves custom merge-message options by reaching the same
// finish state machine; the resulting parent commit is observable evidence that
// CLI options were forwarded rather than discarded by type inference.
#[test]
fn finish_shorthand_forwards_custom_merge_message() {
    let directory = setup();
    create_topic_commit(
        directory.path(),
        "feature",
        "merge-message",
        "merge-message.txt",
        "merge message content\n",
    );
    let message = "feat: shorthand merge message";

    let finished = git_flow(
        directory.path(),
        &[
            "finish",
            "--no-ff",
            "--merge-message",
            message,
            "--no-fetch",
        ],
    );

    assert!(
        finished.status.success(),
        "shorthand finish with custom message failed: {}",
        output_text(&finished)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["log", "-1", "--format=%s", "develop"]).stdout
        )
        .trim(),
        message
    );
}
