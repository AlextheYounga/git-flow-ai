use std::process::Command;

use super::support::{branch_exists, git, git_flow, initialize, repository};

fn managed_topic_worktree(directory: &std::path::Path, path: &std::path::Path) {
    git(directory, &["branch", "feature/example", "develop"]);
    let added = git_flow(
        directory,
        &[
            "worktree",
            "add",
            "feature/example",
            "--path",
            path.to_str().expect("UTF-8 topic worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
}

// Delete's mergedness preflight must use a branch's configured upstream just
// like Git does; being merged into HEAD is not enough when the upstream differs.
#[test]
fn refuses_delete_when_topic_is_unmerged_into_its_configured_upstream() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let topic_path = worktree_root.path().join("feature/example");
    managed_topic_worktree(directory.path(), &topic_path);
    std::fs::write(topic_path.join("topic.txt"), "merged into develop")
        .expect("write topic change");
    git(&topic_path, &["add", "topic.txt"]);
    git(&topic_path, &["commit", "-m", "Add topic change"]);
    git(directory.path(), &["merge", "--ff-only", "feature/example"]);
    git(
        directory.path(),
        &["branch", "--set-upstream-to=main", "feature/example"],
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "example", "--no-fetch"],
    );
    assert!(!deleted.status.success());
    assert!(
        String::from_utf8_lossy(&deleted.stderr).contains("main"),
        "{}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(topic_path.is_dir());
    assert_eq!(
        String::from_utf8_lossy(&git(&topic_path, &["branch", "--show-current"]).stdout).trim(),
        "feature/example"
    );
}

// Deleting from a topic worktree must compare against its configured parent,
// not whichever unrelated branch happens to be checked out in the main
// worktree after redirecting away from the topic checkout.
#[test]
fn delete_from_topic_worktree_uses_the_configured_parent_for_mergedness() {
    let directory = repository();
    initialize(directory.path());
    std::fs::write(directory.path().join("develop-only.txt"), "develop history")
        .expect("write develop-only change");
    git(directory.path(), &["add", "develop-only.txt"]);
    git(directory.path(), &["commit", "-m", "Advance develop"]);
    git(directory.path(), &["checkout", "main"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let topic_path = worktree_root.path().join("feature/example");
    managed_topic_worktree(directory.path(), &topic_path);

    let deleted = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "delete", "example", "--no-fetch"])
        .current_dir(&topic_path)
        .output()
        .expect("delete a merged topic from its linked worktree");
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(!topic_path.exists());
}
