use std::process::Command;

use super::finish_worktree_support::topic_worktree;
use super::hooks_support::install_hook;
use super::support::{branch_exists, git, git_flow, initialize, repository};

// A rejected remote branch deletion must leave local cleanup for a retry:
// the merged branch and its managed checkout both survive the failed remote
// operation rather than losing the user's only branch worktree.
#[test]
fn remote_delete_rejection_preserves_the_topic_worktree() {
    let directory = repository();
    initialize(directory.path());
    let remote = tempfile::tempdir().expect("create bare remote");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    git(
        directory.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("UTF-8 remote path"),
        ],
    );
    git(directory.path(), &["push", "-u", "origin", "main"]);
    git(directory.path(), &["push", "-u", "origin", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    std::fs::write(topic_path.join("feature.txt"), "topic content").expect("write feature content");
    git(&topic_path, &["add", "feature.txt"]);
    git(&topic_path, &["commit", "-m", "Add feature content"]);
    git(&topic_path, &["push", "-u", "origin", "feature/example"]);
    git(remote.path(), &["config", "receive.denyDeletes", "true"]);

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "example", "--no-fetch", "--no-push"],
    );
    assert!(!finished.status.success());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(topic_path.is_dir());
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:feature.txt"]).stdout),
        "topic content"
    );
}

// A linked topic worktree with an unrelated merge in progress cannot be freed,
// even when its tracked files appear clean after resolution.
#[test]
fn refuses_to_finish_while_the_topic_worktree_has_a_merge_in_progress() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    std::fs::write(topic_path.join("conflict.txt"), "topic version")
        .expect("write topic conflict version");
    git(&topic_path, &["add", "conflict.txt"]);
    git(&topic_path, &["commit", "-m", "Add topic conflict version"]);

    git(directory.path(), &["checkout", "develop"]);
    std::fs::write(directory.path().join("conflict.txt"), "parent version")
        .expect("write parent conflict version");
    git(directory.path(), &["add", "conflict.txt"]);
    git(
        directory.path(),
        &["commit", "-m", "Add parent conflict version"],
    );
    let merge = Command::new("git")
        .args(["merge", "develop"])
        .current_dir(&topic_path)
        .output()
        .expect("start conflicting merge in topic worktree");
    assert!(!merge.status.success());

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "example", "--no-fetch", "--no-push"],
    );
    assert_eq!(finished.status.code(), Some(6));
    let error = String::from_utf8_lossy(&finished.stderr);
    assert!(error.contains("merge in progress"), "{error}");
    assert!(error.contains(topic_path.to_str().expect("UTF-8 topic path")));
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(topic_path.is_dir());
    assert!(
        git(&topic_path, &["rev-parse", "--verify", "-q", "MERGE_HEAD"])
            .status
            .success()
    );
}

// Rebase would need to check out the topic branch in the redirected worktree,
// where Git already holds it; refusing avoids an unrecoverable split operation.
#[test]
fn refuses_rebase_when_the_topic_has_a_separate_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    std::fs::write(topic_path.join("topic.txt"), "topic content").expect("write topic content");
    git(&topic_path, &["add", "topic.txt"]);
    git(&topic_path, &["commit", "-m", "Add topic content"]);

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--rebase",
            "--no-fetch",
            "--no-push",
        ],
    );
    assert_eq!(finished.status.code(), Some(6));
    let error = String::from_utf8_lossy(&finished.stderr);
    assert!(error.contains("--merge") && error.contains("--squash"));
    assert!(error.contains(topic_path.to_str().expect("UTF-8 topic path")));
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(topic_path.is_dir());
    assert!(
        !directory
            .path()
            .join(".git/gitflow/state/merge.json")
            .exists()
    );
}

// The pre-finish hook runs before redirection and can change the topic
// worktree; cleanup must re-check it so the merge never precedes a refusal.
#[test]
fn refuses_when_the_pre_finish_hook_dirties_the_topic_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    let parent_before =
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "develop"]).stdout)
            .trim()
            .to_owned();
    install_hook(
        directory.path(),
        "pre-flow-feature-finish",
        "#!/bin/sh\nprintf scratch > dirty.txt\n",
    );

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "example", "--no-fetch", "--no-push"])
        .current_dir(&topic_path)
        .output()
        .expect("finish from the topic worktree");
    assert_eq!(finished.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&finished.stderr).contains("--force-worktree"));
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "develop"]).stdout).trim(),
        parent_before
    );
    assert!(topic_path.join("dirty.txt").exists());
}

// A version-bump pre-hook commits in the topic checkout before finish redirects
// into its parent, so its new commit must be part of the completed integration.
#[test]
fn pre_finish_hook_commits_on_the_topic_before_redirection() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "main"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    std::fs::write(topic_path.join("feature.txt"), "topic content").expect("write feature content");
    git(&topic_path, &["add", "feature.txt"]);
    git(&topic_path, &["commit", "-m", "Add feature content"]);
    install_hook(
        directory.path(),
        "pre-flow-feature-finish",
        "#!/bin/sh\nset -e\nprintf '1.2.3\\n' > version.txt\ngit add version.txt\ngit commit -q -m 'Hook bumped the version'\n",
    );

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "--no-fetch", "--no-push"])
        .current_dir(&topic_path)
        .output()
        .expect("finish from the topic worktree");
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:feature.txt"]).stdout),
        "topic content"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:version.txt"]).stdout),
        "1.2.3\n"
    );
    assert!(!topic_path.exists());
}

// --ff-only can safely use a topic checkout under --rebase because the
// fast-forward path does not need Git to check out the topic branch elsewhere.
#[test]
fn ff_only_rebase_finishes_a_topic_with_its_own_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    std::fs::write(topic_path.join("feature.txt"), "topic content").expect("write feature content");
    git(&topic_path, &["add", "feature.txt"]);
    git(&topic_path, &["commit", "-m", "Add feature content"]);

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--rebase",
            "--ff-only",
            "--no-fetch",
            "--no-push",
        ],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["show", "develop:feature.txt"]).stdout),
        "topic content"
    );
    assert!(!topic_path.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
}

// Finish must refuse before starting integration when an auto-updated child
// base branch is checked out in another linked worktree.
#[test]
fn refuses_to_update_a_child_base_branch_in_its_own_worktree() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "-b", "idle"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let child_path = worktree_root.path().join("develop");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            child_path.to_str().expect("UTF-8 child worktree path"),
            "develop",
        ],
    );
    let topic_path = worktree_root.path().join("hotfix/example");
    git(directory.path(), &["branch", "hotfix/example", "main"]);
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            topic_path.to_str().expect("UTF-8 topic worktree path"),
            "hotfix/example",
        ],
    );

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["hotfix", "finish", "example", "--no-fetch", "--no-push"])
        .current_dir(&topic_path)
        .output()
        .expect("finish hotfix with child worktree");
    assert_eq!(finished.status.code(), Some(6));
    let error = String::from_utf8_lossy(&finished.stderr);
    assert!(error.contains("develop"), "{error}");
    assert!(error.contains(child_path.to_str().expect("UTF-8 child path")));
    assert!(branch_exists(directory.path(), "hotfix/example"));
    assert!(topic_path.is_dir());
    assert!(
        !directory
            .path()
            .join(".git/gitflow/state/merge.json")
            .exists()
    );
}
