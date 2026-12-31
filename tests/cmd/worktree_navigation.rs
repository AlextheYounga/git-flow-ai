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

// A failed add must not replace a shell's existing navigation destination with
// a path that Git never registered as a worktree.
#[test]
fn failed_add_leaves_the_navigation_file_unchanged() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("occupied");
    std::fs::create_dir(&destination).expect("create occupied destination");
    std::fs::write(destination.join("keep.txt"), "preserve").expect("write obstruction");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "previous destination\n").expect("write prior destination");

    let added = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "worktree",
            "add",
            "feature/example",
            "--path",
            destination.to_str().expect("UTF-8 occupied path"),
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("attempt add into an occupied directory");
    assert!(!added.status.success());
    assert_eq!(
        std::fs::read_to_string(&cd_file).expect("read navigation destination"),
        "previous destination\n"
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("keep.txt")).expect("read obstruction"),
        "preserve"
    );
}

// Failure to write the optional shell handoff is a warning, not a failed
// worktree creation: the durable Git operation succeeds and remains usable.
#[test]
fn add_warns_but_succeeds_when_the_navigation_file_cannot_be_written() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    let cd_file_is_directory = worktree_root.path().join("destination");
    std::fs::create_dir(&cd_file_is_directory).expect("make navigation target a directory");

    let added = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "worktree",
            "add",
            "feature/example",
            "--path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--quiet",
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file_is_directory)
        .output()
        .expect("add a worktree with an unwritable navigation target");
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(destination.join(".git").exists());
    assert!(String::from_utf8_lossy(&added.stderr).contains("Warning:"));
    assert!(String::from_utf8_lossy(&added.stderr).contains("navigation destination"));
}

// Without a shell integration the command explains how to switch manually;
// --quiet suppresses only that setup hint, not creation or the destination.
#[test]
fn add_prints_manual_switch_instructions_unless_quiet() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    git(directory.path(), &["branch", "feature/quiet", "develop"]);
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
        ],
    );
    assert!(added.status.success());
    let output = String::from_utf8_lossy(&added.stdout);
    assert!(output.contains(&format!("To switch to it: cd {}", destination.display())));
    assert!(output.contains("shell-init"));

    let quiet_path = worktree_root.path().join("feature/quiet");
    let quiet = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/quiet",
            "--path",
            quiet_path.to_str().expect("UTF-8 quiet worktree path"),
            "--quiet",
        ],
    );
    assert!(quiet.status.success());
    assert!(quiet_path.join(".git").exists());
    assert!(!String::from_utf8_lossy(&quiet.stdout).contains("shell-init"));

    let no_cd_path = worktree_root.path().join("feature/no-cd");
    git(directory.path(), &["branch", "feature/no-cd", "develop"]);
    let no_cd_file = worktree_root.path().join("no-cd-destination");
    std::fs::write(&no_cd_file, "").expect("create empty navigation file");
    let no_cd = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "worktree",
            "add",
            "feature/no-cd",
            "--path",
            no_cd_path.to_str().expect("UTF-8 no-cd worktree path"),
            "--quiet",
            "--no-cd",
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &no_cd_file)
        .output()
        .expect("add a worktree without a shell handoff");
    assert!(no_cd.status.success());
    assert!(no_cd_path.join(".git").exists());
    assert!(
        std::fs::read_to_string(no_cd_file)
            .expect("read no-cd navigation file")
            .is_empty()
    );
}

// Removal writes a navigation destination only when the command is running
// inside the checkout it successfully removes, never for an outside invocation
// or a refused dirty-worktree operation.
#[test]
fn remove_writes_navigation_only_after_removing_the_invoking_worktree() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/outside", "develop"]);
    git(directory.path(), &["branch", "feature/dirty", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let outside_path = worktree_root.path().join("outside");
    let dirty_path = worktree_root.path().join("dirty");
    for (branch, path) in [
        ("feature/outside", &outside_path),
        ("feature/dirty", &dirty_path),
    ] {
        let added = git_flow(
            directory.path(),
            &[
                "worktree",
                "add",
                branch,
                "--path",
                path.to_str().expect("UTF-8 worktree path"),
                "--quiet",
                "--no-cd",
            ],
        );
        assert!(
            added.status.success(),
            "worktree add failed: {}",
            String::from_utf8_lossy(&added.stderr)
        );
    }
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let removed_from_outside = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "remove", "feature/outside"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("remove a worktree from outside it");
    assert!(removed_from_outside.status.success());
    assert!(
        std::fs::read_to_string(&cd_file)
            .expect("read navigation file")
            .is_empty()
    );

    std::fs::write(dirty_path.join("scratch.txt"), "preserve").expect("dirty the linked worktree");
    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "remove", "feature/dirty"])
        .current_dir(&dirty_path)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("refuse to remove a dirty worktree");
    assert_eq!(refused.status.code(), Some(6));
    assert!(
        std::fs::read_to_string(&cd_file)
            .expect("read navigation file")
            .is_empty()
    );
    assert!(dirty_path.join("scratch.txt").exists());
}
