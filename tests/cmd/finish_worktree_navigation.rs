use std::process::Command;

use super::finish_worktree_support::topic_worktree;
use super::support::{branch_exists, git, git_flow, initialize, repository};

// Child auto-update may move the redirected checkout from a topic's parent to
// the final landing branch; navigation must follow that actual surviving
// worktree instead of recomputing the original parent location.
#[test]
fn navigation_uses_the_worktree_that_landed_on_the_updated_child_branch() {
    let directory = repository();
    initialize(directory.path());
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
    std::fs::write(topic_path.join("hotfix.txt"), "hotfix content").expect("write hotfix content");
    git(&topic_path, &["add", "hotfix.txt"]);
    git(&topic_path, &["commit", "-m", "Add hotfix content"]);
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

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
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("finish hotfix from its worktree");
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", main_path.display())
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&main_path, &["branch", "--show-current"]).stdout).trim(),
        "develop"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&main_path, &["show", "develop:hotfix.txt"]).stdout),
        "hotfix content"
    );
    assert!(!topic_path.exists());
}

// A resumable finish rechecks cleanup before continuing; once the user opts
// into forced worktree removal, the same persisted merge can complete safely.
#[test]
fn continue_can_force_remove_a_worktree_dirtied_during_conflict_resolution() {
    let directory = repository();
    initialize(directory.path());
    super::support::allow_unsafe_merge(directory.path());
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
    let conflicted = git_flow(
        directory.path(),
        &["feature", "finish", "example", "--no-fetch", "--no-push"],
    );
    assert!(!conflicted.status.success());
    assert!(
        git(
            directory.path(),
            &["rev-parse", "--verify", "-q", "MERGE_HEAD"]
        )
        .status
        .success()
    );

    std::fs::write(directory.path().join("conflict.txt"), "resolved version")
        .expect("resolve finish conflict");
    git(directory.path(), &["add", "conflict.txt"]);
    std::fs::write(topic_path.join("scratch.txt"), "untracked")
        .expect("dirty topic worktree during recovery");

    let refused = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--continue",
            "--no-fetch",
            "--no-push",
        ],
    );
    assert_eq!(refused.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force-worktree"));
    assert!(
        directory
            .path()
            .join(".git/gitflow/state/merge.json")
            .exists()
    );

    let continued = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--continue",
            "--force-worktree",
            "--no-fetch",
            "--no-push",
        ],
    );
    assert!(
        continued.status.success(),
        "finish continue failed: {}",
        String::from_utf8_lossy(&continued.stderr)
    );
    assert!(!topic_path.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(
        !directory
            .path()
            .join(".git/gitflow/state/merge.json")
            .exists()
    );
}
