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
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feature/"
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
    for topic in ["feature", "bugfix", "release", "hotfix", "support"] {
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
