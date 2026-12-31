use super::support::{config_value, run_git, run_git_flow};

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

// The upstream re-init scenarios reject non-interactive changes without
// `--force`, then allow the same update with it. The config value observed from
// Git distinguishes an actual reconfiguration from a message-only success.
#[test]
fn requires_force_and_applies_forced_prefix_change() {
    let directory = committed_repository();
    let initial = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(initial.status.success());
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feature/"
    );

    let rejected = run_git_flow(directory.path(), &["init", "--feature", "feat/"]);
    assert_eq!(rejected.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("--force"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feature/"
    );

    let forced = run_git_flow(directory.path(), &["init", "--force", "--feature", "feat/"]);
    assert!(
        forced.status.success(),
        "forced init failed: {}",
        String::from_utf8_lossy(&forced.stderr)
    );
    assert!(String::from_utf8_lossy(&forced.stdout).contains("Reconfiguring git-flow"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feat/"
    );
}

// Changing from classic to GitHub Flow with `--force` must apply the selected
// preset even though stale classic keys may remain in Git config. The feature
// parent is the observable relationship consumed by future branch starts.
#[test]
fn force_applies_a_different_preset() {
    let directory = committed_repository();
    let initial = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(initial.status.success());
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.develop.type"),
        "base"
    );

    let output = run_git_flow(directory.path(), &["init", "--preset", "github", "--force"]);
    assert!(
        output.status.success(),
        "forced preset change failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.parent"),
        "main"
    );
}

// `--custom` is another explicit configuration mode and must not bypass the
// existing-initialization guard. The command should fail before consuming
// interactive answers or changing the established feature prefix.
#[test]
fn custom_mode_requires_force_when_already_initialized() {
    let directory = committed_repository();
    let initial = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(initial.status.success());

    let output = run_git_flow(directory.path(), &["init", "--custom"]);
    assert_eq!(output.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&output.stderr).contains("already initialized"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feature/"
    );
}

// `--force` on a fresh repository is an ordinary initialization, not a
// reconfiguration. This preserves useful output and avoids implying an existing
// setup was replaced when no prior marker was present.
#[test]
fn force_on_fresh_repository_does_not_report_reconfiguration() {
    let directory = committed_repository();

    let output = run_git_flow(directory.path(), &["init", "--defaults", "--force"]);
    assert!(
        output.status.success(),
        "fresh forced init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Initializing git-flow with default settings"));
    assert!(!stdout.contains("Reconfiguring git-flow"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
}
