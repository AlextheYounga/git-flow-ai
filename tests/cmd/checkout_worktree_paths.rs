use std::process::Command;

use super::support::{git, git_flow, initialize, repository};

// Checkout must navigate to the main worktree when the requested topic already
// lives there; it must not try to check the same ref out in the linked caller.
#[test]
fn checkout_navigates_to_a_topic_in_the_main_worktree() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/shared", "develop"]);
    git(directory.path(), &["checkout", "feature/shared"]);
    git(directory.path(), &["branch", "runner", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked caller");
    let caller = worktree_root.path().join("runner");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            caller.to_str().expect("UTF-8 caller worktree path"),
            "runner",
        ],
    );
    let cd_file = worktree_root.path().join("destination");

    let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "checkout", "shared", "--worktree"])
        .current_dir(&caller)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("navigate to topic in the main worktree");
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", directory.path().display())
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&caller, &["branch", "--show-current"]).stdout).trim(),
        "runner"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "feature/shared"
    );
}

// Unlike start, checkout does not interpret a topic type's worktree default as
// a request to create a second checkout; without --worktree it switches the
// branch in the caller's current worktree.
#[test]
fn checkout_ignores_the_topic_type_worktree_default() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create configured destination");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.worktree", "true"],
    );
    git(directory.path(), &["branch", "feature/example", "develop"]);

    let checkout = git_flow(directory.path(), &["feature", "checkout", "example"]);
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "feature/example"
    );
    assert!(!worktree_root.path().join("feature/example").exists());
}

// --no-cd suppresses shell handoff only; with --worktree, branch identity stays
// in the current checkout while the new linked worktree remains registered.
#[test]
fn checkout_worktree_no_cd_leaves_the_navigation_file_empty() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    let destination = worktree_root.path().join("feature/example");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "feature",
            "checkout",
            "example",
            "--worktree",
            "--no-cd",
            "--quiet",
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("create a checkout without shell navigation");
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert!(destination.join(".git").exists());
    assert!(
        std::fs::read_to_string(cd_file)
            .expect("read navigation file")
            .is_empty()
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
}

// Without --force, checkout refuses an occupied destination before registering
// a worktree or writing a shell handoff, preserving both the caller's branch
// and the obstructing file.
#[test]
fn checkout_worktree_refuses_an_occupied_path_without_force() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let destination = worktree_root.path().join("feature/example");
    std::fs::create_dir_all(&destination).expect("create occupied destination");
    std::fs::write(destination.join("keep.txt"), "preserve").expect("write obstruction");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "checkout", "example", "--worktree"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("checkout to an occupied worktree path");
    assert_eq!(checkout.status.code(), Some(6));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("keep.txt")).expect("read obstruction"),
        "preserve"
    );
    assert!(
        std::fs::read_to_string(cd_file)
            .expect("read navigation file")
            .is_empty()
    );
    assert!(
        !String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
        )
        .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
}

// A broken shell handoff cannot undo a successful checkout creation; it emits
// a warning while leaving the caller on its original branch and the new
// worktree available at the printed path.
#[test]
fn checkout_warns_but_succeeds_when_the_navigation_file_cannot_be_written() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let destination = worktree_root.path().join("feature/example");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    let cd_file_is_directory = worktree_root.path().join("destination");
    std::fs::create_dir(&cd_file_is_directory).expect("make navigation target a directory");

    let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "checkout", "example", "--worktree", "--quiet"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file_is_directory)
        .output()
        .expect("checkout with an unwritable navigation target");
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert!(destination.join(".git").exists());
    assert!(String::from_utf8_lossy(&checkout.stderr).contains("Warning:"));
    assert!(String::from_utf8_lossy(&checkout.stderr).contains("navigation destination"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
}

// --force is inert without --worktree; classic checkout still switches the
// current worktree and does not create another checkout.
#[test]
fn force_without_worktree_keeps_classic_checkout_behavior() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    git(
        directory.path(),
        &[
            "config",
            "gitflow.worktreePath",
            destination.to_str().expect("UTF-8 worktree path"),
        ],
    );

    let checkout = git_flow(
        directory.path(),
        &["feature", "checkout", "example", "--force", "--no-cd"],
    );
    assert!(checkout.status.success());
    assert!(String::from_utf8_lossy(&checkout.stdout).contains("Switched to branch"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "feature/example"
    );
    assert!(!destination.exists());
}
