use super::support::{branch_exists, config_value, git, git_flow, initialize, repository};

// --all removes both the linked checkout and its branch, clears worktree
// provenance, and drops git-flow's recorded base state so no stale branch
// metadata outlives the deleted branch.
#[test]
fn remove_all_deletes_a_merged_branch_with_its_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "example",
            "--worktree-path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--no-fetch",
            "--no-note",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature/example.base").as_deref(),
        Some("develop")
    );

    let removed = git_flow(
        directory.path(),
        &["worktree", "remove", "feature/example", "--all"],
    );
    assert!(
        removed.status.success(),
        "worktree remove --all failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!destination.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature/example.base"),
        None
    );
    assert!(
        String::from_utf8_lossy(&removed.stdout).contains("branch deleted"),
        "success output should report the branch deletion: {}",
        String::from_utf8_lossy(&removed.stdout)
    );
}

// Safe branch deletion applies to --all: an unmerged branch is refused before
// the worktree is touched so nothing is lost without --force, while --force
// authorizes deleting both the unmerged branch and its dirty checkout.
#[test]
fn remove_all_preserves_unmerged_branch_until_force() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/example",
            "--path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    std::fs::write(destination.join("topic.txt"), "unmerged topic content")
        .expect("write unmerged topic content");
    git(&destination, &["add", "topic.txt"]);
    git(
        &destination,
        &["commit", "-m", "Add unmerged topic content"],
    );

    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "remove", "feature/example", "--all"])
        .current_dir(&destination)
        .output()
        .expect("attempt --all removal from inside the worktree");
    assert!(!refused.status.success());
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(error.contains("not fully merged"), "{error}");
    assert!(error.contains("--force"), "{error}");
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(destination.join("topic.txt").exists());
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed").as_deref(),
        Some("true")
    );

    std::fs::write(destination.join("scratch.txt"), "discard when forced")
        .expect("write untracked file");
    let forced = git_flow(
        directory.path(),
        &["worktree", "remove", "feature/example", "--all", "--force"],
    );
    assert!(
        forced.status.success(),
        "forced remove --all failed: {}",
        String::from_utf8_lossy(&forced.stderr)
    );
    assert!(!destination.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
}
