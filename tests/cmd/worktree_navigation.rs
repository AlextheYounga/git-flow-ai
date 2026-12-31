use super::support::{git, git_flow, initialize, repository};

// An explicit --path is written to the shell navigation channel only after
// creation succeeds; an active channel also suppresses the interactive setup
// tip because the wrapper already provides automatic directory switching.
#[test]
fn add_writes_the_created_path_to_an_active_shell() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("custom-checkout");
    let cd_file = worktree_root.path().join("destination");

    let added = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "worktree",
            "add",
            "feature/example",
            "--path",
            destination.to_str().expect("UTF-8 worktree path"),
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("add a worktree with shell navigation enabled");
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", destination.display())
    );
    assert!(!String::from_utf8_lossy(&added.stdout).contains("Tip:"));
}

// Removing the worktree that contains the command's current directory must
// redirect the calling shell to the surviving main checkout after cleanup.
#[test]
fn remove_from_inside_navigates_to_the_main_worktree() {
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
    let cd_file = worktree_root.path().join("destination");

    let removed = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "remove", "feature/example"])
        .current_dir(&destination)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("remove the worktree containing the command");
    assert!(
        removed.status.success(),
        "worktree remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!destination.exists());
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", directory.path().display())
    );
}
