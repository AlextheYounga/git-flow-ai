use super::support::{branch_exists, config_value, run_git, run_git_flow};

fn committed_repository() -> tempfile::TempDir {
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
    directory
}

// The upstream flag scenario verifies that explicit branch names, topic
// prefixes, and tag prefixes are persisted together and that the renamed base
// refs are created from the resulting configuration.
#[test]
fn applies_all_init_overrides_and_creates_renamed_base_branches() {
    let directory = committed_repository();
    let output = run_git_flow(
        directory.path(),
        &[
            "init",
            "--main",
            "custom-main",
            "--develop",
            "custom-dev",
            "--feature",
            "feat/",
            "--fix",
            "bug/",
            "--refactor",
            "rf/",
            "--release",
            "rel/",
            "--hotfix",
            "hot/",
            "--support",
            "sup/",
            "--tag",
            "v",
        ],
    );
    assert!(
        output.status.success(),
        "flag-based init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.custom-main.type"),
        "base"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.custom-dev.parent"),
        "custom-main"
    );
    for (key, expected) in [
        ("gitflow.branch.feature.prefix", "feat/"),
        ("gitflow.branch.fix.prefix", "bug/"),
        ("gitflow.branch.refactor.prefix", "rf/"),
        ("gitflow.branch.release.prefix", "rel/"),
        ("gitflow.branch.hotfix.prefix", "hot/"),
        ("gitflow.branch.support.prefix", "sup/"),
        ("gitflow.branch.release.tagprefix", "v"),
        ("gitflow.branch.hotfix.tagprefix", "v"),
    ] {
        assert_eq!(config_value(directory.path(), key), expected, "{key}");
    }
    assert!(branch_exists(directory.path(), "custom-main"));
    assert!(branch_exists(directory.path(), "custom-dev"));
}

// GitLab's base chain is production → staging → main. Verifying both persisted
// parents and created refs protects preset relationships that later integrate
// commands depend on.
#[test]
fn gitlab_preset_creates_its_base_branch_chain() {
    let directory = committed_repository();
    let output = run_git_flow(directory.path(), &["init", "--preset", "gitlab"]);
    assert!(
        output.status.success(),
        "gitlab init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.staging.parent"),
        "production"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.main.parent"),
        "staging"
    );
    for branch in ["production", "staging", "main"] {
        assert!(branch_exists(directory.path(), branch), "missing {branch}");
    }
}
