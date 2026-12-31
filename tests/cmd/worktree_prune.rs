use super::support::{branch_exists, git, git_flow, initialize, repository};

// Prune removes Git's stale administrative entry and its matching local
// provenance marker while leaving the branch ref itself intact.
#[test]
fn prune_removes_stale_entries_and_their_markers() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    git(directory.path(), &["branch", "feature/keep", "develop"]);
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
    let live_destination = worktree_root.path().join("feature/keep");
    let live = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/keep",
            "--path",
            live_destination.to_str().expect("UTF-8 live worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(live.status.success());
    std::fs::remove_dir_all(&destination).expect("remove worktree directory manually");

    let before = git_flow(directory.path(), &["worktree", "list"]);
    assert!(
        String::from_utf8_lossy(&before.stdout)
            .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
    let pruned = git_flow(directory.path(), &["worktree", "prune"]);
    assert!(
        pruned.status.success(),
        "worktree prune failed: {}",
        String::from_utf8_lossy(&pruned.stderr)
    );
    assert!(
        String::from_utf8_lossy(&pruned.stdout)
            .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
    let after = git_flow(directory.path(), &["worktree", "list"]);
    assert!(String::from_utf8_lossy(&after.stdout).contains("feature/keep"));
    assert!(!String::from_utf8_lossy(&after.stdout).contains("feature/example"));
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/keep.managed")
            .as_deref(),
        Some("true")
    );
}

// A managed checkout detached by hand no longer owns the branch marker; prune
// sweeps that stale provenance without removing the still-valid detached
// worktree registration.
#[test]
fn prune_clears_provenance_after_a_managed_worktree_is_detached() {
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
    assert!(added.status.success());
    git(&destination, &["checkout", "--detach"]);

    let pruned = git_flow(directory.path(), &["worktree", "prune"]);
    assert!(
        pruned.status.success(),
        "worktree prune failed: {}",
        String::from_utf8_lossy(&pruned.stderr)
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
    let listing = git_flow(directory.path(), &["worktree", "list"]);
    assert!(listing.status.success());
    assert!(String::from_utf8_lossy(&listing.stdout).contains("(detached)"));
    assert!(String::from_utf8_lossy(&listing.stdout).contains("(unmanaged)"));
    assert!(destination.is_dir());
}

// An initialized repository with no linked checkouts has a successful, explicit
// empty result rather than a blank listing that could look like a failed query.
#[test]
fn list_reports_when_no_linked_worktrees_exist() {
    let directory = repository();
    initialize(directory.path());

    let listing = git_flow(directory.path(), &["worktree", "list"]);
    assert!(
        listing.status.success(),
        "worktree list failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&listing.stdout),
        "No linked worktrees found\n"
    );
}
