use super::support::{branch_exists, config_value, run_git, run_git_flow};

fn empty_repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("create empty repository directory");
    run_git(directory.path(), &["init", "--initial-branch=main"]);
    directory
}

// When branch creation would need an initial commit, missing identity must fail
// before git-flow config or refs are written. A second attempt must fail for the
// same reason, not be misclassified as an already initialized repository.
#[test]
fn missing_identity_leaves_repository_uninitialized() {
    let directory = empty_repository();

    let first = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert_eq!(first.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&first.stderr).contains("git user identity is not configured"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
    assert!(!branch_exists(directory.path(), "main"));
    assert!(!branch_exists(directory.path(), "develop"));

    let second = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert_eq!(second.status.code(), Some(6));
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(stderr.contains("git user identity is not configured"));
    assert!(!stderr.contains("already initialized"));
}

// `--no-create-branches` means init does not need to create an initial commit,
// so a missing identity must not block writing the selected workflow config.
// The absent refs and present config distinguish this path from a failed init.
#[test]
fn no_create_branches_skips_identity_precondition() {
    let directory = empty_repository();

    let output = run_git_flow(
        directory.path(),
        &["init", "--defaults", "--no-create-branches"],
    );
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert!(!branch_exists(directory.path(), "main"));
    assert!(!branch_exists(directory.path(), "develop"));
}
