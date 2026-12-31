use std::process::Command;

use super::support::{git, initialize, repository};

// Provenance is repository-local: a similarly named global marker must not
// claim a hand-created worktree is managed in every repository on the machine.
#[test]
fn global_worktree_marker_does_not_claim_local_ownership() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let path = worktree_root.path().join("example");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            path.to_str().expect("UTF-8 worktree path"),
            "feature/example",
        ],
    );
    let global_config = worktree_root.path().join("global.gitconfig");
    git(
        directory.path(),
        &[
            "config",
            "--file",
            global_config.to_str().expect("UTF-8 global config path"),
            "gitflow.worktree.feature/example.managed",
            "true",
        ],
    );

    let topic_listing = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "list", "--worktrees"])
        .current_dir(directory.path())
        .env("GIT_CONFIG_GLOBAL", &global_config)
        .output()
        .expect("list topic worktrees with a global marker");
    assert!(topic_listing.status.success());
    let topic_output = String::from_utf8_lossy(&topic_listing.stdout);
    let topic_row = topic_output
        .lines()
        .find(|line| line.contains("example"))
        .expect("topic row");
    assert!(topic_row.contains("(unmanaged)"), "{topic_row}");

    let worktree_listing = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "list"])
        .current_dir(directory.path())
        .env("GIT_CONFIG_GLOBAL", &global_config)
        .output()
        .expect("list worktrees with a global marker");
    assert!(worktree_listing.status.success());
    let worktree_output = String::from_utf8_lossy(&worktree_listing.stdout);
    let worktree_row = worktree_output
        .lines()
        .find(|line| line.contains("feature/example"))
        .expect("linked worktree row");
    assert!(worktree_row.contains("(unmanaged)"), "{worktree_row}");
}
