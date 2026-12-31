use std::process::Command;

use super::support::{allow_unsafe_merge, branch_exists, git, git_flow, initialize, repository};

// Two topic branches that redirect to the same parent checkout cannot share
// its merge state: the second finish must preserve the first conflict so it
// remains resumable from the original topic worktree.
#[test]
fn busy_parent_worktree_rejects_a_second_finish_without_losing_recovery() {
    let directory = repository();
    initialize(directory.path());
    allow_unsafe_merge(directory.path());
    git(directory.path(), &["checkout", "main"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    let parent_path = worktree_root.path().join("develop");
    let parent_added = git_flow(
        directory.path(),
        &["worktree", "add", "develop", "--quiet", "--no-cd"],
    );
    assert!(
        parent_added.status.success(),
        "parent worktree add failed: {}",
        String::from_utf8_lossy(&parent_added.stderr)
    );
    assert!(parent_path.is_dir());

    for name in ["first", "second"] {
        git(
            directory.path(),
            &["branch", &format!("feature/{name}"), "develop"],
        );
        let added = git_flow(
            directory.path(),
            &[
                "worktree",
                "add",
                &format!("feature/{name}"),
                "--quiet",
                "--no-cd",
            ],
        );
        assert!(
            added.status.success(),
            "topic worktree add failed: {}",
            String::from_utf8_lossy(&added.stderr)
        );
    }
    let first_path = worktree_root.path().join("feature/first");
    let second_path = worktree_root.path().join("feature/second");
    std::fs::write(first_path.join("conflict.txt"), "first topic version")
        .expect("write first topic conflict");
    git(&first_path, &["add", "conflict.txt"]);
    git(
        &first_path,
        &["commit", "-m", "Add first topic conflict version"],
    );
    std::fs::write(parent_path.join("conflict.txt"), "parent version")
        .expect("write parent conflict");
    git(&parent_path, &["add", "conflict.txt"]);
    git(
        &parent_path,
        &["commit", "-m", "Add parent conflict version"],
    );

    let first_finish = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "first", "--no-fetch", "--no-push"])
        .current_dir(&first_path)
        .output()
        .expect("start first finish");
    assert!(!first_finish.status.success());
    assert!(
        git(&parent_path, &["rev-parse", "--verify", "-q", "MERGE_HEAD"])
            .status
            .success()
    );

    let second_finish = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "second", "--no-fetch", "--no-push"])
        .current_dir(&second_path)
        .output()
        .expect("attempt second finish against busy parent");
    assert!(!second_finish.status.success());
    assert!(String::from_utf8_lossy(&second_finish.stderr).contains("feature/first"));
    assert!(branch_exists(directory.path(), "feature/first"));
    assert!(branch_exists(directory.path(), "feature/second"));
    assert!(
        git(&parent_path, &["rev-parse", "--verify", "-q", "MERGE_HEAD"])
            .status
            .success()
    );

    std::fs::write(parent_path.join("conflict.txt"), "resolved version")
        .expect("resolve first finish conflict");
    git(&parent_path, &["add", "conflict.txt"]);
    let continued = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "feature",
            "finish",
            "first",
            "--continue",
            "--no-fetch",
            "--no-push",
        ])
        .current_dir(&first_path)
        .output()
        .expect("continue first finish from its original worktree");
    assert!(
        continued.status.success(),
        "finish continue failed: {}",
        String::from_utf8_lossy(&continued.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/first"));
    assert!(!first_path.exists());
    assert!(branch_exists(directory.path(), "feature/second"));
}

// Child-base updates can move the redirect target off the original parent
// branch. Continue/abort must find the persisted finish state across worktrees
// rather than recomputing its old redirect destination.
#[test]
fn abort_finds_finish_state_after_child_update_moves_the_redirect() {
    let directory = repository();
    initialize(directory.path());
    allow_unsafe_merge(directory.path());
    git(directory.path(), &["checkout", "-b", "idle"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    let main_path = worktree_root.path().join("main");
    let main_added = git_flow(
        directory.path(),
        &["worktree", "add", "main", "--quiet", "--no-cd"],
    );
    assert!(
        main_added.status.success(),
        "main worktree add failed: {}",
        String::from_utf8_lossy(&main_added.stderr)
    );
    assert!(main_path.is_dir());

    let scratch_path = worktree_root.path().join("develop-scratch");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            scratch_path.to_str().expect("UTF-8 scratch path"),
            "develop",
        ],
    );
    std::fs::write(scratch_path.join("conflict.txt"), "develop version")
        .expect("write child conflict");
    git(&scratch_path, &["add", "conflict.txt"]);
    git(
        &scratch_path,
        &["commit", "-m", "Add develop conflict version"],
    );
    git(
        directory.path(),
        &[
            "worktree",
            "remove",
            scratch_path.to_str().expect("UTF-8 scratch path"),
        ],
    );

    let topic_path = worktree_root.path().join("hotfix/example");
    git(directory.path(), &["branch", "hotfix/example", "main"]);
    let topic_added = git_flow(
        directory.path(),
        &["worktree", "add", "hotfix/example", "--quiet", "--no-cd"],
    );
    assert!(
        topic_added.status.success(),
        "hotfix worktree add failed: {}",
        String::from_utf8_lossy(&topic_added.stderr)
    );
    std::fs::write(topic_path.join("conflict.txt"), "hotfix version")
        .expect("write hotfix conflict");
    git(&topic_path, &["add", "conflict.txt"]);
    git(
        &topic_path,
        &["commit", "-m", "Add hotfix conflict version"],
    );

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "hotfix",
            "finish",
            "example",
            "--notag",
            "--no-fetch",
            "--no-push",
        ])
        .current_dir(&topic_path)
        .output()
        .expect("finish hotfix and update child base");
    assert!(!finished.status.success());
    let merge_head = Command::new("git")
        .args(["rev-parse", "--verify", "-q", "MERGE_HEAD"])
        .current_dir(&main_path)
        .output()
        .expect("inspect child update merge state");
    assert!(
        merge_head.status.success(),
        "finish did not stop in the child update: stdout={} stderr={}",
        String::from_utf8_lossy(&finished.stdout),
        String::from_utf8_lossy(&finished.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&main_path, &["branch", "--show-current"]).stdout).trim(),
        "develop"
    );

    let aborted = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["hotfix", "finish", "example", "--abort"])
        .current_dir(&topic_path)
        .output()
        .expect("abort child update from original hotfix worktree");
    assert!(
        aborted.status.success(),
        "finish abort failed: {}",
        String::from_utf8_lossy(&aborted.stderr)
    );
    let merge_head = Command::new("git")
        .args(["rev-parse", "--verify", "-q", "MERGE_HEAD"])
        .current_dir(&main_path)
        .output()
        .expect("inspect aborted child update merge state");
    assert!(!merge_head.status.success());
    assert!(branch_exists(directory.path(), "hotfix/example"));
    assert!(topic_path.is_dir());
}
