use std::process::Command;

use super::hooks_support::install_hook;
use super::support::{branch_exists, git, git_flow, initialize, repository};

// A start path override is also a creation request: the topic ref must be
// checked out only in the new worktree, while the invoking checkout stays put.
#[test]
fn worktree_path_creates_a_managed_worktree_without_moving_main_head() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    let destination_arg = destination.to_str().expect("UTF-8 worktree path");

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "example",
            "--worktree-path",
            destination_arg,
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&destination, &["branch", "--show-current"]).stdout).trim(),
        "feature/example"
    );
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

// The navigation channel must receive an absolute destination only after the
// worktree exists, so a shell wrapper can safely change into the new checkout.
#[test]
fn worktree_start_writes_its_destination_to_the_calling_shell() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    let cd_file = worktree_root.path().join("destination");

    let started = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "feature",
            "start",
            "example",
            "--worktree-path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--no-fetch",
            "--quiet",
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run git-flow start");
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", destination.display())
    );
}

// An occupied target is a preflight refusal: it must not run a pre-start hook or
// leave behind a branch, worktree registration, or marker that would make a
// retry appear successful.
#[test]
fn occupied_worktree_path_leaves_no_start_artifacts() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    std::fs::create_dir_all(&destination).expect("create occupied destination");
    std::fs::write(destination.join("keep.txt"), "preserve").expect("write obstruction");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");
    let hook_marker = worktree_root.path().join("pre-hook-ran");
    install_hook(
        directory.path(),
        "pre-flow-feature-start",
        &format!("#!/bin/sh\nprintf ran > '{}'\n", hook_marker.display()),
    );

    let started = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "feature",
            "start",
            "example",
            "--worktree-path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--no-fetch",
            "--quiet",
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run git-flow start");
    assert_eq!(started.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&started.stderr).contains("already exists and is not empty"));
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(
        !git(directory.path(), &["worktree", "list", "--porcelain"])
            .stdout
            .windows(b"refs/heads/feature/example".len())
            .any(|window| window == b"refs/heads/feature/example")
    );
    let marker = Command::new("git")
        .args([
            "config",
            "--local",
            "--get",
            "gitflow.worktree.feature/example.managed",
        ])
        .current_dir(directory.path())
        .output()
        .expect("read absent worktree marker");
    assert_eq!(marker.status.code(), Some(1));
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read empty navigation file"),
        ""
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("keep.txt")).expect("read obstruction"),
        "preserve"
    );
    assert!(!hook_marker.exists());
}
