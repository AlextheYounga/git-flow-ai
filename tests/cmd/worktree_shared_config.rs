use super::support::{branch_exists, config_value, git, git_flow, repository};

// Managed-worktree provenance belongs only to local Git config. Shared config
// status and sync must ignore it so another clone neither adopts nor deletes a
// machine-specific cleanup decision.
#[test]
fn worktree_marker_stays_local_during_shared_config_sync() {
    let directory = repository();
    let initialized = git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(
        initialized.status.success(),
        "shared initialization failed: {}",
        String::from_utf8_lossy(&initialized.stderr)
    );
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
    assert!(added.status.success());
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed").as_deref(),
        Some("true")
    );
    assert!(
        !std::fs::read_to_string(directory.path().join(".gitflow"))
            .expect("read shared config")
            .contains("worktree.")
    );

    let before_sync = git_flow(directory.path(), &["config", "status"]);
    assert!(
        before_sync.status.success(),
        "config status reported marker drift: {}",
        String::from_utf8_lossy(&before_sync.stderr)
    );
    let synced = git_flow(directory.path(), &["config", "sync"]);
    assert!(
        synced.status.success(),
        "config sync failed: {}",
        String::from_utf8_lossy(&synced.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed").as_deref(),
        Some("true")
    );
    assert!(branch_exists(directory.path(), "feature/example"));
    let after_sync = git_flow(directory.path(), &["config", "status"]);
    assert!(
        after_sync.status.success(),
        "config status reported drift after sync: {}",
        String::from_utf8_lossy(&after_sync.stderr)
    );
}
