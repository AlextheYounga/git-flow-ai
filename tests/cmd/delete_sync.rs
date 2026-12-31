use super::{
    integrate_support::{branch_tip, commit_on, output_text},
    remote_feature_support::{
        create_pushed_feature, push_remote_commit, setup_with_tracking_remote,
    },
    support::{branch_exists, git, git_flow},
};

// A topic behind its remote must not be deleted, and the preflight must
// recommend delete-specific recovery rather than the finish command.
#[test]
fn behind_remote_blocks_delete_with_delete_recovery() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "behind-delete");
    push_remote_commit(
        remote.path(),
        "feature/behind-delete",
        "remote-only.txt",
        "remote-only change",
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "behind-delete", "--fetch"],
    );

    assert_eq!(
        deleted.status.code(),
        Some(6),
        "expected topic sync validation failure: {}",
        output_text(&deleted)
    );
    let output = output_text(&deleted);
    assert!(output.contains("behind"));
    assert!(output.contains("git flow feature delete --force"));
    assert!(!output.contains("finish --force"));
    assert!(branch_exists(directory.path(), "feature/behind-delete"));
}

// `--force` bypasses the behind-remote safety check and makes the requested
// local deletion explicit, even though remote-only commits will be discarded.
#[test]
fn force_deletes_a_topic_behind_its_remote() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "forced-behind");
    push_remote_commit(
        remote.path(),
        "feature/forced-behind",
        "remote-only.txt",
        "remote-only change",
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "forced-behind", "--fetch", "--force"],
    );

    assert!(
        deleted.status.success(),
        "forced delete should bypass sync validation: {}",
        output_text(&deleted)
    );
    assert!(!branch_exists(directory.path(), "feature/forced-behind"));
}

// A topic with distinct local and remote commits must not be deleted, because
// either side contains work the other does not; the force hint stays delete-specific.
#[test]
fn diverged_remote_blocks_delete_with_delete_recovery() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "diverged-delete");
    push_remote_commit(
        remote.path(),
        "feature/diverged-delete",
        "remote-only.txt",
        "remote-only change",
    );
    commit_on(
        directory.path(),
        "feature/diverged-delete",
        "local-only.txt",
        "local-only change\n",
        "local-only change",
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "diverged-delete", "--fetch"],
    );

    assert_eq!(
        deleted.status.code(),
        Some(6),
        "expected topic sync validation failure: {}",
        output_text(&deleted)
    );
    let output = output_text(&deleted);
    assert!(output.contains("diverged"));
    assert!(output.contains("git flow feature delete --force"));
    assert!(!output.contains("finish --force"));
    assert!(branch_exists(directory.path(), "feature/diverged-delete"));
}

// Skipping the fetch does not skip a cached sync check; an already-known
// behind state must still protect the branch from accidental deletion.
#[test]
fn no_fetch_still_rejects_cached_behind_topic() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "cached-behind");
    push_remote_commit(
        remote.path(),
        "feature/cached-behind",
        "remote-only.txt",
        "remote-only change",
    );
    git(
        directory.path(),
        &["fetch", "origin", "feature/cached-behind"],
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "cached-behind", "--no-fetch"],
    );

    assert_eq!(
        deleted.status.code(),
        Some(6),
        "expected cached sync validation failure: {}",
        output_text(&deleted)
    );
    assert!(!output_text(&deleted).contains("Fetching from remote"));
    assert!(output_text(&deleted).contains("behind"));
    assert!(branch_exists(directory.path(), "feature/cached-behind"));
}

// Ahead is tolerated by the sync gate so it can report the state, while Git's
// own mergedness rule remains the final guard against deleting unpublished work.
#[test]
fn ahead_topic_is_noted_but_git_refuses_nonforce_delete() {
    let (directory, _remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "ahead-delete");
    commit_on(
        directory.path(),
        "feature/ahead-delete",
        "local-only.txt",
        "local-only content\n",
        "local-only change",
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "ahead-delete", "--fetch"],
    );

    assert!(!deleted.status.success());
    assert!(
        output_text(&deleted)
            .contains("Note: Local branch 'feature/ahead-delete' is 1 commit(s) ahead of remote")
    );
    assert!(branch_exists(directory.path(), "feature/ahead-delete"));
}

// Delete's optional fetch is advisory: transport failure should be reported,
// then cached tracking state and Git's ordinary mergedness check decide whether
// local cleanup can proceed.
#[test]
fn fetch_failure_is_nonfatal_when_cached_topic_is_in_sync() {
    let (directory, _remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "fetch-failure");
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

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "fetch-failure", "--fetch"],
    );

    assert!(
        deleted.status.success(),
        "fetch failure should not block local delete: {}",
        output_text(&deleted)
    );
    assert!(output_text(&deleted).contains("Could not fetch topic branch"));
    assert!(!branch_exists(directory.path(), "feature/fetch-failure"));
}

// A topic merged through a remote PR becomes safely deletable after fetching
// and fast-forwarding its checked-out parent, even when the topic remote ref
// was deleted by the merge process.
#[test]
fn fetch_fast_forwards_parent_for_remotely_merged_topic() {
    let (directory, remote) = setup_with_tracking_remote();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "remote-merged", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "feature/remote-merged",
        "feature.txt",
        "feature work\n",
        "feature work",
    );
    git(
        directory.path(),
        &["push", "origin", "feature/remote-merged"],
    );
    let parent_before = branch_tip(directory.path(), "develop");

    let clone = tempfile::tempdir().expect("create remote clone");
    git(
        clone.path(),
        &[
            "clone",
            remote.path().to_str().expect("UTF-8 remote path"),
            ".",
        ],
    );
    git(clone.path(), &["config", "user.name", "Test User"]);
    git(clone.path(), &["config", "user.email", "test@example.com"]);
    git(clone.path(), &["checkout", "--track", "origin/develop"]);
    git(
        clone.path(),
        &[
            "merge",
            "--no-ff",
            "-m",
            "Merge feature/remote-merged",
            "origin/feature/remote-merged",
        ],
    );
    git(clone.path(), &["push", "origin", "develop"]);
    let remote_parent = branch_tip(clone.path(), "develop");
    git(
        clone.path(),
        &["push", "origin", "--delete", "feature/remote-merged"],
    );
    git(directory.path(), &["checkout", "develop"]);

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "remote-merged", "--fetch"],
    );

    assert!(
        deleted.status.success(),
        "remote-merged topic should be deletable after parent fast-forward: {}",
        output_text(&deleted)
    );
    assert!(output_text(&deleted).contains("Fetching from remote"));
    assert_ne!(parent_before, remote_parent);
    assert_eq!(branch_tip(directory.path(), "develop"), remote_parent);
    assert!(!branch_exists(directory.path(), "feature/remote-merged"));
}
