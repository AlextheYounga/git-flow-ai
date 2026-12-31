use super::support::{
    branch_exists, config_env, config_value, run_git, run_git_flow, run_git_flow_with_env,
    seed_global_identity,
};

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

// Each commit identity field is required independently. The two upstream
// partial-identity cases are exercised through separate real repositories so a
// configured name cannot accidentally satisfy the missing email, or vice versa.
#[test]
fn partial_identity_reports_the_missing_field() {
    for (configured_key, configured_value, missing_key) in [
        ("user.name", "Only Name", "user.email"),
        ("user.email", "only@example.com", "user.name"),
    ] {
        let directory = empty_repository();
        run_git(
            directory.path(),
            &["config", "--local", configured_key, configured_value],
        );

        let output = run_git_flow(directory.path(), &["init", "--defaults"]);
        assert_eq!(output.status.code(), Some(6));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(missing_key), "{stderr}");
        assert!(stderr.contains("git user identity is not configured"));
        assert_eq!(config_value(directory.path(), "gitflow.version"), "");
    }
}

// An explicitly configured whitespace-only name is equivalent to an unset
// identity. This protects the fast-fail path from relying only on key presence.
#[test]
fn whitespace_only_identity_is_missing() {
    let directory = empty_repository();
    run_git(directory.path(), &["config", "--local", "user.name", "   "]);
    run_git(
        directory.path(),
        &["config", "--local", "user.email", "test@example.com"],
    );

    let output = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert_eq!(output.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&output.stderr).contains("user.name"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}

// A fresh repository can create its initial empty commit when identity is
// available globally. The commit count and empty tree show that branch setup
// adds no README or other working-tree content on the user's behalf.
#[test]
fn initializes_empty_repository_with_one_empty_commit() {
    let directory = empty_repository();
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let commits = run_git(directory.path(), &["rev-list", "--count", "main"]);
    assert_eq!(String::from_utf8_lossy(&commits.stdout).trim(), "1");
    let changes = run_git(
        directory.path(),
        &["diff-tree", "--no-commit-id", "-r", "HEAD"],
    );
    assert!(changes.stdout.is_empty());
    assert!(!directory.path().join("README.md").exists());
}

// Existing history makes identity irrelevant to init because no new commit is
// needed. Unsetting both local fields after the first commit proves the command
// checks the repository's commit state rather than requiring identity always.
#[test]
fn existing_commits_allow_init_without_identity() {
    let directory = empty_repository();
    run_git(
        directory.path(),
        &["config", "--local", "user.name", "Temporary User"],
    );
    run_git(
        directory.path(),
        &["config", "--local", "user.email", "temporary@example.com"],
    );
    std::fs::write(directory.path().join("README.md"), "# Test repository")
        .expect("write initial file");
    run_git(directory.path(), &["add", "README.md"]);
    run_git(directory.path(), &["commit", "-m", "Initial commit"]);
    run_git(
        directory.path(),
        &["config", "--local", "--unset", "user.name"],
    );
    run_git(
        directory.path(),
        &["config", "--local", "--unset", "user.email"],
    );

    let output = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(branch_exists(directory.path(), "main"));
    assert!(branch_exists(directory.path(), "develop"));
    assert_eq!(
        config_value(directory.path(), "gitflow.initialized"),
        "true"
    );
}
