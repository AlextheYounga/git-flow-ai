use std::process::Command;

use super::hooks_support::install_hook;
use super::support::{branch_exists, config_value, git, git_flow, initialize, repository};

fn add_topic_worktree(directory: &std::path::Path, destination: &std::path::Path, managed: bool) {
    git(directory, &["branch", "feature/example", "develop"]);
    if managed {
        let added = git_flow(
            directory,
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
    } else {
        git(
            directory,
            &[
                "worktree",
                "add",
                destination.to_str().expect("UTF-8 worktree path"),
                "feature/example",
            ],
        );
    }
}

// Delete removes a clean managed checkout before deleting its branch and clears
// provenance, so no stale worktree entry or ownership marker survives.
#[test]
fn removes_a_clean_managed_worktree_with_its_branch() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);

    let deleted = git_flow(directory.path(), &["feature", "delete", "example"]);
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!destination.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
    let worktrees = git(directory.path(), &["worktree", "list", "--porcelain"]);
    assert!(
        !String::from_utf8_lossy(&worktrees.stdout)
            .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
}

// A hand-created checkout is detached rather than removed, preserving user
// files while freeing the branch ref for deletion.
#[test]
fn detaches_an_unmanaged_worktree_and_keeps_its_directory() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, false);
    std::fs::write(destination.join("scratch.txt"), "preserve me").expect("write untracked file");

    let deleted = git_flow(directory.path(), &["feature", "delete", "example"]);
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(destination.is_dir());
    assert_eq!(
        std::fs::read_to_string(destination.join("scratch.txt")).expect("read preserved file"),
        "preserve me"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&destination, &["rev-parse", "--abbrev-ref", "HEAD"]).stdout)
            .trim(),
        "HEAD"
    );
}

// --keep-worktree is the managed-worktree equivalent of a safe detach: branch
// deletion succeeds while the checkout and its files remain available at HEAD.
#[test]
fn keep_worktree_detaches_a_managed_checkout() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "example", "--keep-worktree"],
    );
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(destination.is_dir());
    assert_eq!(
        String::from_utf8_lossy(&git(&destination, &["rev-parse", "--abbrev-ref", "HEAD"]).stdout)
            .trim(),
        "HEAD"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
}

// Dirty managed worktrees block deletion before the branch or files change;
// --force-worktree explicitly permits removing both.
#[test]
fn refuses_dirty_worktree_until_force_worktree_is_requested() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);
    std::fs::write(destination.join("scratch.txt"), "keep me")
        .expect("write untracked worktree file");

    let refused = git_flow(directory.path(), &["feature", "delete", "example"]);
    assert_eq!(refused.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--force-worktree"));
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(destination.join("scratch.txt").exists());

    let deleted = git_flow(directory.path(), &["feature", "delete", "example", "-W"]);
    assert!(
        deleted.status.success(),
        "forced delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(!destination.exists());
}

// The ordinary mergedness guard must run before freeing a worktree, so an
// unmerged branch refusal preserves its checkout and provenance.
#[test]
fn preserves_worktree_when_unmerged_branch_deletion_is_refused() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);
    std::fs::write(destination.join("unmerged.txt"), "topic commit").expect("write topic content");
    git(&destination, &["add", "unmerged.txt"]);
    git(
        &destination,
        &["commit", "-m", "Add unmerged topic content"],
    );

    let refused = git_flow(directory.path(), &["feature", "delete", "example"]);
    assert!(!refused.status.success());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(destination.is_dir());
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.worktree.feature/example.managed"
                ]
            )
            .stdout
        )
        .trim(),
        "true"
    );
}

// When delete is invoked from the managed checkout it redirects Git operations
// before removal and writes the main checkout as the shell's safe destination.
#[test]
fn deleting_from_inside_worktree_navigates_to_the_main_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let deleted = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "delete", "example"])
        .current_dir(&destination)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run delete from linked worktree");
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!destination.exists());
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", directory.path().display())
    );
}

// The post-delete hook must run from a surviving checkout after removing the
// worktree that invoked the command, rather than inheriting a stale cwd.
#[test]
fn post_delete_hook_runs_from_a_surviving_worktree() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);
    let marker = worktree_root.path().join("post-delete-cwd");
    install_hook(
        directory.path(),
        "post-flow-feature-delete",
        &format!("#!/bin/sh\npwd > '{}'\n", marker.display()),
    );

    let deleted = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "delete", "example"])
        .current_dir(&destination)
        .output()
        .expect("delete from topic worktree");
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!destination.exists());
    let hook_directory =
        std::fs::read_to_string(marker).expect("post-delete hook should write its cwd");
    assert!(
        !hook_directory
            .trim()
            .contains(destination.to_str().expect("UTF-8 deleted worktree path"))
    );
}

// --force-worktree authorizes deleting dirty files but does not authorize
// deleting an unmerged branch; --force is a separate branch-policy decision.
#[test]
fn force_worktree_alone_does_not_force_delete_an_unmerged_branch() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    add_topic_worktree(directory.path(), &destination, true);
    std::fs::write(destination.join("topic.txt"), "unmerged topic commit")
        .expect("write topic content");
    git(&destination, &["add", "topic.txt"]);
    git(
        &destination,
        &["commit", "-m", "Add unmerged topic content"],
    );
    std::fs::write(destination.join("scratch.txt"), "untracked data")
        .expect("write untracked data");

    let refused = git_flow(
        directory.path(),
        &["feature", "delete", "example", "--force-worktree"],
    );
    assert!(!refused.status.success());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(destination.join("topic.txt").exists());
    assert!(destination.join("scratch.txt").exists());

    let deleted = git_flow(
        directory.path(),
        &[
            "feature",
            "delete",
            "example",
            "--force",
            "--force-worktree",
        ],
    );
    assert!(
        deleted.status.success(),
        "forced delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(!destination.exists());
}

// Worktree cleanup flags are inert for a branch checked out in the main
// worktree; only linked checkouts need detach or removal behavior.
#[test]
fn worktree_flags_are_noops_for_a_main_worktree_branch() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "main-checkout",
            "--no-fetch",
            "--no-note",
        ],
    );
    assert!(started.status.success());
    let deleted = git_flow(
        directory.path(),
        &[
            "feature",
            "delete",
            "main-checkout",
            "--keep-worktree",
            "--force-worktree",
        ],
    );
    assert!(
        deleted.status.success(),
        "delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/main-checkout"));
    assert!(
        !String::from_utf8_lossy(&deleted.stdout)
            .to_lowercase()
            .contains("worktree")
    );
}
