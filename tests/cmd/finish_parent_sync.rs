use super::{
    integrate_support::{branch_tip, commit_on, output_text},
    remote_feature_support::{
        create_pushed_feature, push_remote_commit, setup_with_tracking_remote,
    },
    support::{branch_exists, git, git_flow},
};

// A stale parent must not receive a finish merge. This verifies the parent
// check independently from the topic check, which is in sync with its remote.
#[test]
fn parent_behind_remote_blocks_finish() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "parent-behind");
    push_remote_commit(
        remote.path(),
        "develop",
        "remote-develop.txt",
        "remote develop change",
    );
    let parent_before = branch_tip(directory.path(), "develop");

    let finished = git_flow(directory.path(), &["feature", "finish", "parent-behind"]);

    assert_eq!(
        finished.status.code(),
        Some(6),
        "expected parent sync validation failure: {}",
        output_text(&finished)
    );
    assert!(output_text(&finished).contains("base branch 'develop'"));
    assert!(output_text(&finished).contains("behind"));
    assert_eq!(branch_tip(directory.path(), "develop"), parent_before);
    assert!(branch_exists(directory.path(), "feature/parent-behind"));
}

// A parent that is ahead of its remote is safe: its local commits are already
// present in the merge target, so finish should keep them and integrate the
// topic rather than requiring an unrelated push.
#[test]
fn parent_ahead_of_remote_allows_finish() {
    let (directory, _remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "parent-ahead");
    commit_on(
        directory.path(),
        "develop",
        "local-develop.txt",
        "local develop content\n",
        "local develop change",
    );

    let finished = git_flow(directory.path(), &["feature", "finish", "parent-ahead"]);

    assert!(
        finished.status.success(),
        "parent ahead should be accepted: {}",
        output_text(&finished)
    );
    assert!(!branch_exists(directory.path(), "feature/parent-ahead"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["show", "develop:local-develop.txt"]).stdout
        )
        .trim(),
        "local develop content"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:feature.txt"]).stdout)
            .trim(),
        "feature content"
    );
}

// `--no-fetch` avoids network access, not synchronization validation; the
// cached upstream ref still protects finish from landing on a stale parent.
#[test]
fn no_fetch_still_checks_cached_parent_tracking_state() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "cached-parent");
    push_remote_commit(
        remote.path(),
        "develop",
        "remote-develop.txt",
        "remote develop change",
    );
    git(directory.path(), &["fetch", "origin", "develop"]);
    let parent_before = branch_tip(directory.path(), "develop");

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "cached-parent", "--no-fetch"],
    );

    assert_eq!(
        finished.status.code(),
        Some(6),
        "expected cached parent sync validation failure: {}",
        output_text(&finished)
    );
    assert!(!output_text(&finished).contains("Fetching from remote"));
    assert!(output_text(&finished).contains("base branch 'develop'"));
    assert_eq!(branch_tip(directory.path(), "develop"), parent_before);
    assert!(branch_exists(directory.path(), "feature/cached-parent"));
}

// When the remote deletes the parent ref, the stale tracking ref must be
// pruned and ignored; it must not falsely block an otherwise valid finish.
#[test]
fn missing_remote_parent_ref_skips_sync_check() {
    let (directory, remote) = setup_with_tracking_remote();
    create_pushed_feature(directory.path(), "missing-parent");
    let remover = tempfile::tempdir().expect("create remote clone");
    git(
        remover.path(),
        &[
            "clone",
            remote.path().to_str().expect("UTF-8 remote path"),
            ".",
        ],
    );
    git(remover.path(), &["push", "origin", "--delete", "develop"]);

    let finished = git_flow(directory.path(), &["feature", "finish", "missing-parent"]);

    assert!(
        finished.status.success(),
        "missing parent ref should not block finish: {}",
        output_text(&finished)
    );
    assert!(
        output_text(&finished)
            .contains("Remote branch for base 'develop' not found; skipping parent sync check")
    );
    assert!(!branch_exists(directory.path(), "feature/missing-parent"));
}

// Parent sync validation is conditional on a configured upstream; fetching an
// untracked parent does not create tracking policy or block finish.
#[test]
fn parent_without_tracking_branch_skips_sync_check() {
    let (directory, remote) = setup_with_tracking_remote();
    git(directory.path(), &["branch", "--unset-upstream", "develop"]);
    create_pushed_feature(directory.path(), "untracked-parent");
    push_remote_commit(
        remote.path(),
        "develop",
        "remote-develop.txt",
        "remote develop change",
    );

    let finished = git_flow(directory.path(), &["feature", "finish", "untracked-parent"]);

    assert!(
        finished.status.success(),
        "parent without tracking should not block finish: {}",
        output_text(&finished)
    );
    assert!(!branch_exists(directory.path(), "feature/untracked-parent"));
}
