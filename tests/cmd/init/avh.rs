use super::support::{config_value, run_git, run_git_flow};

// The upstream AVH migration scenario imports legacy branch names, prefixes,
// and version-tag settings without requiring `--force`. The resulting config
// and the retained legacy key prove the command migrated rather than erased
// the existing AVH setup.
#[test]
fn imports_existing_git_flow_avh_configuration() {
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
    for (key, value) in [
        ("gitflow.branch.master", "main"),
        ("gitflow.branch.develop", "dev"),
        ("gitflow.prefix.feature", "feat/"),
        ("gitflow.prefix.release", "rel/"),
        ("gitflow.prefix.hotfix", "fix/"),
        ("gitflow.prefix.versiontag", "ver-"),
    ] {
        run_git(directory.path(), &["config", key, value]);
    }

    let output = run_git_flow(directory.path(), &["init"]);
    assert!(
        output.status.success(),
        "AVH import failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("Found existing git-flow-avh configuration, importing")
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.dev.type"),
        "base"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.dev.parent"),
        "main"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feat/"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.release.tagprefix"),
        "ver-"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.hotfix.tagprefix"),
        "ver-"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.master"),
        "main"
    );
}
