use std::process::Command;

use super::finish_worktree_support::topic_worktree;
use super::support::{branch_exists, git, git_flow, initialize, repository};

// Finish must remove a clean managed worktree before deleting its branch, while
// preserving the configured parent and keeping the main checkout usable.
#[test]
fn finish_removes_a_clean_managed_topic_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let destination = worktree_root.path().join("feature/example");

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "example", "--no-fetch", "--no-push"],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(!destination.exists());
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
}

// A dirty managed worktree must block finish before integration; the explicit
// worktree-force flag then authorizes removing it without changing branch policy.
#[test]
fn finish_refuses_dirty_worktree_until_force_worktree_is_requested() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let destination = worktree_root.path().join("feature/example");
    std::fs::write(destination.join("untracked.txt"), "preserve until forced")
        .expect("write untracked file");
    let parent_before =
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "develop"]).stdout)
            .trim()
            .to_owned();

    let refused = git_flow(
        directory.path(),
        &["feature", "finish", "example", "--no-fetch", "--no-push"],
    );
    assert_eq!(refused.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force-worktree"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "develop"]).stdout).trim(),
        parent_before
    );
    assert!(destination.join("untracked.txt").exists());

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--no-fetch",
            "--no-push",
            "--force-worktree",
        ],
    );
    assert!(
        finished.status.success(),
        "forced finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(!destination.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
}

// --keep-worktree removes the branch but preserves the directory on detached
// HEAD, which is the nondestructive cleanup choice for a managed checkout.
#[test]
fn finish_can_keep_a_managed_worktree_detached() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let destination = worktree_root.path().join("feature/example");

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--no-fetch",
            "--no-push",
            "--keep-worktree",
        ],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(destination.is_dir());
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        String::from_utf8_lossy(&git(&destination, &["rev-parse", "--abbrev-ref", "HEAD"]).stdout)
            .trim(),
        "HEAD"
    );
}

// Finishing from inside the topic worktree must run integration elsewhere and
// leave the calling shell a surviving parent-worktree destination.
#[test]
fn finish_redirects_away_from_its_own_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "--no-fetch", "--no-push"])
        .current_dir(&topic_path)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run finish from topic worktree");
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(!topic_path.exists());
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", directory.path().display())
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
}

// When the topic's parent already has a linked checkout, finish redirects into
// that checkout and returns the shell there rather than to the main worktree.
#[test]
fn finish_navigates_to_the_parent_worktree_when_one_exists() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    git(directory.path(), &["checkout", "main"]);
    let parent_path = worktree_root.path().join("develop");
    let parent_added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "develop",
            "--path",
            parent_path.to_str().expect("UTF-8 parent worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(
        parent_added.status.success(),
        "parent worktree add failed: {}",
        String::from_utf8_lossy(&parent_added.stderr)
    );
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "--no-fetch", "--no-push"])
        .current_dir(&topic_path)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("finish from topic worktree");
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", parent_path.display())
    );
    assert!(!topic_path.exists());
    assert!(parent_path.is_dir());
    assert!(!branch_exists(directory.path(), "feature/example"));
}

// Keeping the branch leaves its managed worktree attached and marked, even
// when cleanup flags are also supplied, because no worktree cleanup is needed.
#[test]
fn keeping_the_branch_leaves_its_worktree_untouched() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    topic_worktree(directory.path(), worktree_root.path());
    let topic_path = worktree_root.path().join("feature/example");

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "example",
            "--keep",
            "--force-worktree",
            "--no-fetch",
            "--no-push",
        ],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(topic_path.is_dir());
    assert_eq!(
        String::from_utf8_lossy(&git(&topic_path, &["branch", "--show-current"]).stdout).trim(),
        "feature/example"
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed")
            .as_deref(),
        Some("true")
    );
}

// A dirty worktree created outside git-flow is detached and preserved by
// finish; only managed worktrees are eligible for destructive removal.
#[test]
fn finish_detaches_a_dirty_unmanaged_worktree_without_losing_files() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let topic_path = worktree_root.path().join("handmade");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            topic_path.to_str().expect("UTF-8 worktree path"),
            "feature/example",
        ],
    );
    std::fs::write(topic_path.join("scratch.txt"), "keep me").expect("write untracked file");

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "example", "--no-fetch", "--no-push"],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(topic_path.join("scratch.txt").exists());
    assert_eq!(
        String::from_utf8_lossy(&git(&topic_path, &["rev-parse", "--abbrev-ref", "HEAD"]).stdout)
            .trim(),
        "HEAD"
    );
}

// A hand-created checkout stays on disk after finish even when it is dirty;
// invoking there must not emit a navigation destination because that directory
// survives detached at the same location.
#[test]
fn finish_detaches_a_dirty_unmanaged_worktree_without_navigating() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let topic_path = worktree_root.path().join("handmade");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            topic_path.to_str().expect("UTF-8 worktree path"),
            "feature/example",
        ],
    );
    std::fs::write(topic_path.join("scratch.txt"), "keep me").expect("write untracked file");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let finished = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "finish", "example", "--no-fetch", "--no-push"])
        .current_dir(&topic_path)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("finish from handmade worktree");
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(topic_path.is_dir());
    assert_eq!(
        std::fs::read_to_string(topic_path.join("scratch.txt")).expect("read preserved file"),
        "keep me"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&topic_path, &["rev-parse", "--abbrev-ref", "HEAD"]).stdout)
            .trim(),
        "HEAD"
    );
    assert!(
        std::fs::read_to_string(cd_file)
            .expect("read navigation file")
            .is_empty()
    );
}

// Worktree flags are a no-op for a topic branch checked out in the main
// worktree; finish still follows the ordinary branch lifecycle and prints no
// worktree cleanup message.
#[test]
fn worktree_flags_do_not_change_finish_in_the_main_worktree() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(
        directory.path(),
        &["feature", "start", "main-checkout", "--no-fetch"],
    );
    assert!(started.status.success());

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "main-checkout",
            "--keep-worktree",
            "--force-worktree",
            "--no-fetch",
            "--no-push",
        ],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/main-checkout"));
    assert!(
        !String::from_utf8_lossy(&finished.stdout)
            .to_lowercase()
            .contains("worktree")
    );
}
