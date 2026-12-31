use std::process::Command;

use super::support::{git, git_flow, initialize, repository};

// If a topic already lives in a linked worktree, checkout must navigate there
// instead of trying to hold the same branch in the main worktree as well.
#[test]
fn navigates_to_an_existing_linked_worktree() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let destination = worktree_root.path().join("feature/example");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            destination.to_str().expect("UTF-8 worktree path"),
            "feature/example",
        ],
    );
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "checkout", "example"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run git-flow checkout");
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(&cd_file).expect("read navigation destination"),
        format!("{}\n", destination.display())
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
    assert!(
        String::from_utf8_lossy(&checkout.stdout).contains("Worktree for branch 'feature/example'")
    );
    assert!(!String::from_utf8_lossy(&checkout.stdout).contains("Switched to branch"));

    let revisit = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "checkout", "exam", "--worktree"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("navigate to an existing worktree with a unique branch prefix");
    assert!(
        revisit.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&revisit.stderr)
    );
    let output = String::from_utf8_lossy(&revisit.stdout);
    assert!(output.contains("Worktree for branch 'feature/example'"));
    assert!(!output.contains("Created worktree"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout,
        )
        .matches(destination.to_str().expect("UTF-8 worktree path"))
        .count(),
        1
    );
}

// --worktree creates and marks a missing checkout, but leaves the invoking
// worktree's current branch unchanged.
#[test]
fn worktree_flag_creates_a_managed_checkout_and_navigates() {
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
        .args(["feature", "checkout", "example", "--worktree"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run git-flow checkout");
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert!(destination.is_dir());
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", destination.display())
    );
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
    let output = String::from_utf8_lossy(&checkout.stdout);
    assert!(output.contains(&format!("To switch to it: cd {}", destination.display())));
    assert!(!output.contains("shell-init"));

    git(directory.path(), &["branch", "feature/quiet", "develop"]);
    let quiet = git_flow(
        directory.path(),
        &["feature", "checkout", "quiet", "--worktree", "--quiet"],
    );
    assert!(
        quiet.status.success(),
        "quiet checkout failed: {}",
        String::from_utf8_lossy(&quiet.stderr)
    );
    assert!(!String::from_utf8_lossy(&quiet.stdout).contains("shell-init"));
    assert!(worktree_root.path().join("feature/quiet/.git").exists());
}

// --force may clear an ordinary occupied directory, but its removal must be
// visible because that is the command's only destructive step.
#[test]
fn force_worktree_replaces_a_plain_directory_and_reports_it() {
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
    std::fs::create_dir_all(&destination).expect("create obstructing directory");
    std::fs::write(destination.join("stale.txt"), "replace this directory")
        .expect("write obstruction");
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "checkout", "example", "--worktree", "--force"])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("run forced worktree checkout");
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    let output = String::from_utf8_lossy(&checkout.stdout);
    assert!(output.contains("Created worktree for branch 'feature/example'"));
    assert!(output.contains("Removed "));
    assert!(!destination.join("stale.txt").exists());
    assert!(destination.join(".git").exists());
    assert_eq!(
        std::fs::read_to_string(cd_file).expect("read navigation destination"),
        format!("{}\n", destination.display())
    );
}

// --force cannot turn an ordinary file into a disposable worktree obstruction;
// it must refuse before registering a worktree or deleting the user's file.
#[test]
fn force_worktree_refuses_to_remove_a_file() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let destination = worktree_root.path().join("feature/example");
    std::fs::create_dir_all(destination.parent().expect("worktree destination parent"))
        .expect("create worktree destination parent");
    std::fs::write(&destination, "preserve this file").expect("write obstructing file");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );

    let checkout = git_flow(
        directory.path(),
        &["feature", "checkout", "example", "--worktree", "--force"],
    );
    assert_eq!(checkout.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&checkout.stderr).contains("it is a file"));
    assert_eq!(
        std::fs::read_to_string(&destination).expect("read preserved obstruction"),
        "preserve this file"
    );
    assert!(
        !String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
        )
        .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
}

// A worktree registration or repository-shaped obstruction is never a plain
// directory that --force may discard; refusal must preserve the occupant and
// leave the shell's navigation channel untouched.
#[test]
fn force_worktree_refuses_registered_worktrees_and_repository_directories() {
    for obstruction in ["registered-worktree", "git-file", "git-directory"] {
        let directory = repository();
        initialize(directory.path());
        let worktree_root = tempfile::tempdir().expect("create worktree root");
        let destination = worktree_root.path().join("shared");
        git(
            directory.path(),
            &[
                "config",
                "gitflow.worktreePath",
                destination.to_str().expect("UTF-8 worktree path"),
            ],
        );
        git(directory.path(), &["branch", "feature/example", "develop"]);
        git(directory.path(), &["branch", "feature/other", "develop"]);

        if obstruction == "registered-worktree" {
            git(
                directory.path(),
                &[
                    "worktree",
                    "add",
                    destination.to_str().expect("UTF-8 worktree path"),
                    "feature/other",
                ],
            );
        } else {
            std::fs::create_dir_all(&destination).expect("create repository-shaped obstruction");
            std::fs::write(destination.join("sentinel.txt"), "preserve me")
                .expect("write obstruction sentinel");
            if obstruction == "git-file" {
                std::fs::write(destination.join(".git"), "gitdir: /elsewhere\n")
                    .expect("create .git file");
            } else {
                std::fs::create_dir(destination.join(".git")).expect("create .git directory");
                std::fs::write(destination.join(".git/HEAD"), "ref: refs/heads/main\n")
                    .expect("write .git directory sentinel");
            }
        }
        let cd_file = worktree_root.path().join("destination");
        std::fs::write(&cd_file, "").expect("create empty navigation file");

        let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
            .args(["feature", "checkout", "example", "--worktree", "--force"])
            .current_dir(directory.path())
            .env("GIT_FLOW_CD_FILE", &cd_file)
            .output()
            .expect("run guarded forced checkout");
        assert_eq!(
            checkout.status.code(),
            Some(6),
            "{obstruction}: {}",
            String::from_utf8_lossy(&checkout.stderr)
        );
        let error = String::from_utf8_lossy(&checkout.stderr);
        assert!(error.contains(destination.to_str().expect("UTF-8 worktree path")));
        assert!(
            error.contains("git flow worktree remove") || error.contains(".git entry"),
            "{obstruction}: {error}"
        );
        assert!(
            std::fs::read_to_string(&cd_file)
                .expect("read navigation file")
                .is_empty()
        );
        if obstruction == "registered-worktree" {
            assert!(destination.join(".git").exists());
            assert!(
                String::from_utf8_lossy(
                    &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
                )
                .contains(destination.to_str().expect("UTF-8 worktree path"))
            );
        } else {
            assert_eq!(
                std::fs::read_to_string(destination.join("sentinel.txt"))
                    .expect("read preserved sentinel"),
                "preserve me"
            );
        }
    }
}

// Existing Git registrations whose paths vanished or were replaced by
// ordinary files/directories cannot be offered as shell destinations.
#[test]
fn checkout_refuses_missing_or_replaced_worktree_directories() {
    for replacement in ["missing", "directory", "file"] {
        let directory = repository();
        initialize(directory.path());
        let root = tempfile::tempdir().expect("create linked worktree root");
        let destination = root.path().join("feature/example");
        git(directory.path(), &["branch", "feature/example", "develop"]);
        git(
            directory.path(),
            &[
                "worktree",
                "add",
                destination.to_str().expect("UTF-8 worktree path"),
                "feature/example",
            ],
        );
        std::fs::remove_dir_all(&destination).expect("remove registered worktree directory");
        match replacement {
            "directory" => {
                std::fs::create_dir_all(&destination).expect("replace path with directory");
                std::fs::write(destination.join("unrelated.txt"), "not a worktree")
                    .expect("write replacement content");
            }
            "file" => {
                std::fs::write(&destination, "not a worktree").expect("replace path with file");
            }
            _ => {}
        }
        let branch_before =
            String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
                .trim()
                .to_owned();
        let cd_file = root.path().join("destination");
        std::fs::write(&cd_file, "").expect("create empty navigation file");

        let checkout = Command::new(env!("CARGO_BIN_EXE_git-flow"))
            .args(["feature", "checkout", "example"])
            .current_dir(directory.path())
            .env("GIT_FLOW_CD_FILE", &cd_file)
            .output()
            .expect("run checkout against stale worktree entry");
        assert_eq!(
            checkout.status.code(),
            Some(3),
            "{replacement}: {}",
            String::from_utf8_lossy(&checkout.stderr)
        );
        let error = String::from_utf8_lossy(&checkout.stderr);
        assert!(error.contains(destination.to_str().expect("UTF-8 worktree path")));
        assert!(error.contains("git flow worktree prune"));
        assert_eq!(
            String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
                .trim(),
            branch_before
        );
        assert!(
            std::fs::read_to_string(&cd_file)
                .expect("read navigation file")
                .is_empty()
        );
        if replacement == "directory" {
            assert_eq!(
                std::fs::read_to_string(destination.join("unrelated.txt"))
                    .expect("read replacement content"),
                "not a worktree"
            );
        } else if replacement == "file" {
            assert_eq!(
                std::fs::read_to_string(destination).expect("read replacement file"),
                "not a worktree"
            );
        }
    }
}
