use super::{
    integrate_support::{
        branch_tip, commit_on, merge_state_path, output_text, parent_count, setup, tag_is_annotated,
    },
    support::{
        allow_unsafe_merge, branch_exists, config_value, git, git_flow, repository_with_remote,
    },
};

// A normal finish integrates the feature tip into its configured parent, then
// deletes the topic branch and its recorded base. These observable ref/config
// changes protect the basic lifecycle without coupling the test to internals.
#[test]
fn finishes_feature_branch_into_develop() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "my-feature", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    let feature_tip = commit_on(
        directory.path(),
        "feature/my-feature",
        "feature.txt",
        "feature change\n",
        "feature change",
    );

    let finished = git_flow(directory.path(), &["feature", "finish", "my-feature"]);
    assert!(
        finished.status.success(),
        "feature finish failed: {}",
        output_text(&finished)
    );

    assert!(!branch_exists(directory.path(), "feature/my-feature"));
    assert!(branch_exists(directory.path(), "develop"));
    assert_eq!(branch_tip(directory.path(), "develop"), feature_tip);
    assert_eq!(
        String::from_utf8_lossy(
            &super::support::git(directory.path(), &["show", "HEAD:feature.txt"]).stdout
        )
        .trim(),
        "feature change"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &super::support::git(directory.path(), &["branch", "--show-current"]).stdout
        )
        .trim(),
        "develop"
    );
    assert!(
        String::from_utf8_lossy(&super::support::git(directory.path(), &["tag", "--list"]).stdout)
            .trim()
            .is_empty()
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature/my-feature.base"),
        None
    );
    assert!(!merge_state_path(directory.path()).exists());
}

// Release finish tags the integrated parent tip and then updates its configured
// child base branch. This protects the release path's two-branch landing policy.
#[test]
fn finishes_release_with_tag_and_auto_updates_develop() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.branch.release.tagprefix", "v"],
    );
    let started = git_flow(directory.path(), &["release", "start", "1.2", "--no-fetch"]);
    assert!(
        started.status.success(),
        "release start failed: {}",
        output_text(&started)
    );
    let release_tip = commit_on(
        directory.path(),
        "release/1.2",
        "release.txt",
        "release change\n",
        "release change",
    );

    let finished = git_flow(
        directory.path(),
        &["release", "finish", "1.2", "--no-fetch", "--ff-only"],
    );
    assert!(
        finished.status.success(),
        "release finish failed: {}",
        output_text(&finished)
    );

    assert!(!branch_exists(directory.path(), "release/1.2"));
    assert_eq!(branch_tip(directory.path(), "main"), release_tip);
    assert_eq!(branch_tip(directory.path(), "develop"), release_tip);
    assert!(tag_is_annotated(directory.path(), "v1.2"));
    assert_eq!(branch_tip(directory.path(), "v1.2^{commit}"), release_tip);
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
}

// `--ff-only` rejects a release whose parent has independent commits before
// switching branches or writing merge state, leaving the repository ready for
// the user to reconcile and retry.
#[test]
fn ff_only_rejects_diverged_parent_without_mutating_repository() {
    let directory = setup();
    let started = git_flow(directory.path(), &["release", "start", "1.3", "--no-fetch"]);
    assert!(
        started.status.success(),
        "release start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "release/1.3",
        "release.txt",
        "release change\n",
        "release change",
    );
    commit_on(
        directory.path(),
        "main",
        "main-only.txt",
        "independent parent change\n",
        "independent parent change",
    );
    let parent_tip = branch_tip(directory.path(), "main");

    let finished = git_flow(
        directory.path(),
        &["release", "finish", "1.3", "--no-fetch", "--ff-only"],
    );
    assert_eq!(
        finished.status.code(),
        Some(6),
        "expected ff-only validation failure: {}",
        output_text(&finished)
    );
    assert!(output_text(&finished).contains("cannot fast-forward 'main'"));
    assert_eq!(branch_tip(directory.path(), "main"), parent_tip);
    assert!(branch_exists(directory.path(), "release/1.3"));
    assert!(!merge_state_path(directory.path()).exists());
}

// Keeping the local branch leaves both its ref and start-point metadata intact,
// while the completed changes still land on the configured parent.
#[test]
fn keep_local_preserves_topic_branch_and_base_metadata() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "kept", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    let topic_tip = commit_on(
        directory.path(),
        "feature/kept",
        "kept.txt",
        "kept change\n",
        "kept change",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "kept", "--keeplocal"],
    );
    assert!(
        finished.status.success(),
        "feature finish failed: {}",
        output_text(&finished)
    );

    assert!(branch_exists(directory.path(), "feature/kept"));
    assert_eq!(branch_tip(directory.path(), "feature/kept"), topic_tip);
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature/kept.base").as_deref(),
        Some("develop")
    );
    assert_eq!(branch_tip(directory.path(), "develop"), topic_tip);
}

// Squash finish lands the topic's content as one ordinary parent commit; it
// must still delete the source branch even though its original commits are not
// ancestors of the parent afterward.
#[test]
fn squash_finish_creates_one_parent_commit() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "squashed", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "feature/squashed",
        "squashed.txt",
        "squashed content\n",
        "topic content",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "squashed", "--squash", "--no-fetch"],
    );
    assert!(
        finished.status.success(),
        "squash finish failed: {}",
        output_text(&finished)
    );

    assert_eq!(parent_count(directory.path(), "develop"), 1);
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:squashed.txt"]).stdout)
            .trim(),
        "squashed content"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["show", "-s", "--format=%s", "develop"]).stdout
        )
        .trim(),
        "Squashed commit of branch 'feature/squashed'"
    );
    assert!(!branch_exists(directory.path(), "feature/squashed"));
}

// `--no-ff` preserves a merge commit even when the topic can fast-forward its
// parent, maintaining the user's explicit history preference.
#[test]
fn no_ff_finish_creates_merge_commit() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "merge-commit", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "feature/merge-commit",
        "merge-commit.txt",
        "merged content\n",
        "topic content",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "merge-commit", "--no-ff", "--no-fetch"],
    );
    assert!(
        finished.status.success(),
        "no-ff finish failed: {}",
        output_text(&finished)
    );

    assert_eq!(parent_count(directory.path(), "develop"), 2);
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["show", "develop:merge-commit.txt"]).stdout
        )
        .trim(),
        "merged content"
    );
    assert!(!branch_exists(directory.path(), "feature/merge-commit"));
}

// Finish state survives a real Git merge conflict. Continuing after staging a
// resolution completes the merge and cleanup once, without replaying the failed
// operation or leaving persisted recovery state behind.
#[test]
fn continues_finish_after_parent_merge_conflict() {
    let directory = setup();
    allow_unsafe_merge(directory.path());
    let started = git_flow(
        directory.path(),
        &["feature", "start", "conflict", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "develop",
        "conflict.txt",
        "parent version\n",
        "parent conflict change",
    );
    commit_on(
        directory.path(),
        "feature/conflict",
        "conflict.txt",
        "topic version\n",
        "topic conflict change",
    );

    let conflicted = git_flow(
        directory.path(),
        &["feature", "finish", "conflict", "--no-fetch"],
    );
    assert_eq!(
        conflicted.status.code(),
        Some(3),
        "expected a merge conflict: {}",
        output_text(&conflicted)
    );
    assert!(merge_state_path(directory.path()).exists());

    std::fs::write(directory.path().join("conflict.txt"), "resolved version\n")
        .expect("resolve parent conflict");
    git(directory.path(), &["add", "conflict.txt"]);
    let continued = git_flow(directory.path(), &["feature", "finish", "--continue"]);
    assert!(
        continued.status.success(),
        "finish continuation failed: {}",
        output_text(&continued)
    );

    assert!(!branch_exists(directory.path(), "feature/conflict"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:conflict.txt"]).stdout)
            .trim(),
        "resolved version"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
    assert!(!merge_state_path(directory.path()).exists());
}

// A published topic branch is removed from the configured remote by default.
// Checking the remote itself, rather than a possibly stale tracking ref, guards
// against leaving the completed branch published.
#[test]
fn deletes_published_topic_branch_from_remote() {
    let (directory, _remote) = repository_with_remote("origin");
    let started = git_flow(
        directory.path(),
        &["feature", "start", "published", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "feature/published",
        "published.txt",
        "published change\n",
        "published change",
    );
    git(directory.path(), &["push", "origin", "feature/published"]);

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "published", "--no-fetch"],
    );
    assert!(
        finished.status.success(),
        "feature finish failed: {}",
        output_text(&finished)
    );
    assert!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &[
                    "ls-remote",
                    "--heads",
                    "origin",
                    "refs/heads/feature/published"
                ]
            )
            .stdout
        )
        .trim()
        .is_empty()
    );
}
