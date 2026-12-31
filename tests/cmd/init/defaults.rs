use super::support::{branch_exists, config_exists, config_value, run_git, run_git_flow};

// The upstream defaults scenario requires the persisted branch relationships,
// tagging settings, and base refs to remain usable by later workflow commands.
// Running the CLI against a committed repository and reading Git's actual config
// and refs ensures initialization did more than print a success message.
#[test]
fn initializes_default_configuration_and_base_branches() {
    let directory = tempfile::tempdir().expect("create temporary repository directory");
    run_git(directory.path(), &["init", "--initial-branch=main"]);
    run_git(directory.path(), &["config", "user.name", "Test User"]);
    run_git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    std::fs::write(directory.path().join("README.md"), "# Test repository")
        .expect("write initial file");
    run_git(directory.path(), &["add", "README.md"]);
    run_git(directory.path(), &["commit", "-m", "Initial commit"]);

    let output = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Initializing git-flow with default settings"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.main.type"),
        "base"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.develop.parent"),
        "main"
    );
    for (topic, prefix) in [
        ("feature", "feature/"),
        ("fix", "fix/"),
        ("refactor", "refactor/"),
        ("release", "release/"),
        ("hotfix", "hotfix/"),
        ("support", "support/"),
    ] {
        assert_eq!(
            config_value(directory.path(), &format!("gitflow.branch.{topic}.prefix")),
            prefix,
            "unexpected prefix for topic {topic}"
        );
    }
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.refactor.parent"),
        "develop"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.refactor.startPoint"),
        "develop"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.release.tag"),
        "true"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.hotfix.tag"),
        "true"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.release.tagprefix"),
        ""
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.hotfix.tagprefix"),
        ""
    );
    assert!(branch_exists(directory.path(), "main"));
    assert!(branch_exists(directory.path(), "develop"));
    for base in ["main", "develop"] {
        assert!(
            !config_exists(directory.path(), &format!("gitflow.branch.{base}.worktree")),
            "base branch {base} must not have a worktree default"
        );
    }
    for topic in ["feature", "fix", "refactor", "release", "hotfix", "support"] {
        assert_eq!(
            config_value(
                directory.path(),
                &format!("gitflow.branch.{topic}.worktree")
            ),
            "false",
            "topic branch {topic} must have an explicit false worktree default"
        );
    }
}

// The default worktree directory lives inside the repository, so init must add
// it to the repository-local exclude file without discarding existing entries
// or duplicating the pattern on reconfigure. Git's own ignore check and status
// output verify the effect rather than merely inspecting the file contents.
#[test]
fn init_excludes_default_worktrees_directory_and_preserves_existing_excludes() {
    let directory = tempfile::tempdir().expect("create repository directory");
    run_git(directory.path(), &["init", "--initial-branch=main"]);
    run_git(directory.path(), &["config", "user.name", "Test User"]);
    run_git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    std::fs::write(directory.path().join("README.md"), "# Test repository")
        .expect("write initial file");
    run_git(directory.path(), &["add", "README.md"]);
    run_git(directory.path(), &["commit", "-m", "Initial commit"]);
    let exclude = directory.path().join(".git/info/exclude");
    std::fs::create_dir_all(
        exclude
            .parent()
            .expect(".git/info/exclude has a parent directory"),
    )
    .expect("create info directory");
    std::fs::write(&exclude, "# existing entry\n/scratch/\n")
        .expect("seed existing exclude entries");

    let initialized = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(
        initialized.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    let contents = std::fs::read_to_string(&exclude).expect("read exclude file");
    assert!(contents.contains("# existing entry\n"));
    assert!(contents.contains("/scratch/\n"));
    assert_eq!(
        contents
            .lines()
            .filter(|line| *line == "/.worktrees/")
            .count(),
        1,
        "exclude file should contain the worktree pattern once:\n{contents}"
    );
    std::fs::create_dir_all(directory.path().join(".worktrees/fix/login"))
        .expect("create ignored worktree directory");
    let ignored = run_git(
        directory.path(),
        &["check-ignore", "--no-index", ".worktrees/fix/login"],
    );
    assert_eq!(
        String::from_utf8_lossy(&ignored.stdout).trim(),
        ".worktrees/fix/login"
    );
    let status = run_git(directory.path(), &["status", "--porcelain"]);
    assert!(status.stdout.is_empty());

    let reinitialized = run_git_flow(directory.path(), &["init", "--defaults", "--force"]);
    assert!(
        reinitialized.status.success(),
        "forced init failed: {}",
        String::from_utf8_lossy(&reinitialized.stderr)
    );
    let contents = std::fs::read_to_string(&exclude).expect("read exclude file");
    assert_eq!(
        contents
            .lines()
            .filter(|line| *line == "/.worktrees/")
            .count(),
        1,
        "reinit must not duplicate the worktree pattern:\n{contents}"
    );
}
