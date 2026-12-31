use super::{
    integrate_support::{branch_tip, commit_on, output_text},
    remote_feature_support::{
        create_pushed_feature, delete_remote_branch, push_remote_commit, setup_with_tracking_remote,
    },
    support::{branch_exists, git, git_flow},
};

// Finishing a topic that is behind its freshly fetched upstream would discard
// remote-only work. The sync failure must happen before parent integration or
// local/remote branch cleanup.
#[test]
fn topic_behind_remote_blocks_finish_before_mutating_branches() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "behind");
    push_remote_commit(
        remote.path(),
        "feature/behind",
        "remote-only.txt",
        "remote-only change",
    );
    let parent_before = branch_tip(directory.path(), "develop");

    let finished = git_flow(directory.path(), &["feature", "finish", "behind"]);

    assert_eq!(
        finished.status.code(),
        Some(6),
        "expected topic sync validation failure: {}",
        output_text(&finished)
    );
    let output = output_text(&finished);
    assert!(output.contains("feature/behind"));
    assert!(output.contains("behind"));
    assert!(output.contains("--force"));
    assert_eq!(branch_tip(directory.path(), "develop"), parent_before);
    assert!(branch_exists(directory.path(), "feature/behind"));

    let forced = git_flow(
        directory.path(),
        &["feature", "finish", "behind", "--force"],
    );
    assert!(
        forced.status.success(),
        "force should bypass topic sync validation: {}",
        output_text(&forced)
    );
    assert!(!branch_exists(directory.path(), "feature/behind"));
}

// Finish can safely tolerate an ahead topic because its local commits are
// integrated into the parent before cleanup; the note makes the unpushed state
// visible without forcing a redundant push.
#[test]
fn topic_ahead_of_remote_is_noted_and_integrated() {
    let (directory, _remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "ahead");
    commit_on(
        directory.path(),
        "feature/ahead",
        "local-only.txt",
        "local-only content\n",
        "local-only change",
    );

    let finished = git_flow(directory.path(), &["feature", "finish", "ahead"]);

    assert!(
        finished.status.success(),
        "ahead topic should finish: {}",
        output_text(&finished)
    );
    assert!(
        output_text(&finished)
            .contains("Note: Local branch 'feature/ahead' is 1 commit(s) ahead of remote")
    );
    assert!(!branch_exists(directory.path(), "feature/ahead"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:local-only.txt"]).stdout)
            .trim(),
        "local-only content"
    );
}

// When both topic histories contain unique commits, finish must reject the
// divergence rather than silently dropping commits present only on the remote.
#[test]
fn diverged_topic_remote_blocks_finish() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "diverged");
    push_remote_commit(
        remote.path(),
        "feature/diverged",
        "remote-only.txt",
        "remote-only change",
    );
    commit_on(
        directory.path(),
        "feature/diverged",
        "local-only.txt",
        "local-only content\n",
        "local-only change",
    );
    let parent_before = branch_tip(directory.path(), "develop");

    let finished = git_flow(directory.path(), &["feature", "finish", "diverged"]);

    assert_eq!(
        finished.status.code(),
        Some(6),
        "expected topic divergence validation failure: {}",
        output_text(&finished)
    );
    assert!(output_text(&finished).contains("diverged"));
    assert_eq!(branch_tip(directory.path(), "develop"), parent_before);
    assert!(branch_exists(directory.path(), "feature/diverged"));
}

// A deleted topic ref can leave a stale tracking ref that appears ahead of the
// local branch. Finish must prune and ignore that ref instead of rejecting the
// local work as behind.
#[test]
fn missing_remote_topic_ref_skips_stale_tracking_check() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "missing-topic");
    push_remote_commit(
        remote.path(),
        "feature/missing-topic",
        "remote-only.txt",
        "remote-only change",
    );
    git(
        directory.path(),
        &["fetch", "origin", "feature/missing-topic"],
    );
    delete_remote_branch(remote.path(), "feature/missing-topic");

    let finished = git_flow(directory.path(), &["feature", "finish", "missing-topic"]);

    assert!(
        finished.status.success(),
        "deleted remote topic ref should be ignored: {}",
        output_text(&finished)
    );
    assert!(
        output_text(&finished)
            .contains("Remote branch for 'feature/missing-topic' not found; skipping sync check")
    );
    assert!(!branch_exists(directory.path(), "feature/missing-topic"));
    assert!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["branch", "-r", "--list", "origin/feature/missing-topic"]
            )
            .stdout
        )
        .trim()
        .is_empty()
    );
}

// Transport failures are fatal unless the user explicitly forces the finish;
// `--keepremote` isolates that preflight outcome from the later remote deletion.
#[test]
fn fetch_failure_blocks_finish_unless_forced() {
    let (directory, _remote) = setup_with_tracking_remote();
    git(
        directory.path(),
        &["config", "gitflow.feature.finish.keepremote", "true"],
    );
    create_pushed_feature(directory.path(), "broken-remote");
    let invalid_remote = directory.path().join("missing-remote.git");
    git(
        directory.path(),
        &[
            "remote",
            "set-url",
            "origin",
            invalid_remote.to_str().expect("UTF-8 remote path"),
        ],
    );

    let rejected = git_flow(directory.path(), &["feature", "finish", "broken-remote"]);
    assert_eq!(
        rejected.status.code(),
        Some(3),
        "expected fetch failure: {}",
        output_text(&rejected)
    );
    assert!(output_text(&rejected).contains("feature/broken-remote"));
    assert!(output_text(&rejected).contains("--no-fetch"));
    assert!(output_text(&rejected).contains("--force"));
    assert!(branch_exists(directory.path(), "feature/broken-remote"));

    let forced = git_flow(
        directory.path(),
        &["feature", "finish", "broken-remote", "--force"],
    );
    assert!(
        forced.status.success(),
        "force should bypass fetch and sync failures: {}",
        output_text(&forced)
    );
    assert!(!branch_exists(directory.path(), "feature/broken-remote"));
}
