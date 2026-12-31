use super::support::{
    branch_exists, config_env, config_value, file_config_value, run_git, run_git_flow,
    run_git_flow_with_env, seed_config, seed_global_identity,
};

// The upstream --init case resolves the selected trunk before invoking Git.
// Setting an ambient init.defaultBranch to another name and suppressing branch
// creation makes HEAD itself evidence that git-flow's resolved trunk won.
#[test]
fn creates_repository_with_the_resolved_custom_trunk() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    seed_config(&global_file, "init.defaultBranch", "legacy");
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--init", "--main", "trunk", "--no-create-branches"],
        &env,
    );
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let head = super::support::run_git(directory.path(), &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "trunk");
    assert!(!branch_exists(directory.path(), "legacy"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.trunk.type"),
        "base"
    );
}

// An invalid trunk must be rejected before `git init`: Git leaves a repository
// behind even when its initial-branch option fails, so the absence of `.git`
// protects the user's directory from a partially created repository.
#[test]
fn rejects_invalid_trunk_before_creating_repository() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &[
            "init",
            "--init",
            "--main",
            "bad name",
            "--no-create-branches",
        ],
        &env,
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "expected invalid-input exit code, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid branch name: bad name"));
    assert!(!directory.path().join(".git").exists());
    assert_eq!(
        std::fs::read_dir(directory.path())
            .expect("read invocation directory")
            .count(),
        0
    );
}

// The upstream outside-repository failure case preserves the opt-in creation
// contract. With non-interactive stdin and no `--init`, the command must fail
// without creating files, even when Git identity is configured.
#[test]
fn outside_repository_requires_init_opt_in() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert_eq!(
        output.status.code(),
        Some(3),
        "expected Git-error exit code, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("not a git repository. Please run 'git init' first")
    );
    assert!(!directory.path().join(".git").exists());
    assert_eq!(
        std::fs::read_dir(directory.path())
            .expect("read invocation directory")
            .count(),
        0
    );
}

// A global git-flow setup supplies defaults for a new repository; it is not
// an existing local initialization that should block `--init`. The new
// repository must exist and receive the resolved configuration locally.
#[test]
fn existing_global_initialization_does_not_abort_repository_creation() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    seed_config(&global_file, "gitflow.version", "1.0");
    seed_config(&global_file, "gitflow.branch.fix.prefix", "repair/");
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults", "--init"], &env);
    assert!(
        output.status.success(),
        "init --init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(directory.path().join(".git").exists());
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.fix.prefix"),
        "repair/"
    );
}

// `--init` is only an opt-in for a missing repository. When already inside one,
// it must not reinitialize Git or change the commit that the main branch points
// to while ordinary git-flow setup proceeds.
#[test]
fn init_flag_does_not_reinitialize_an_existing_repository() {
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
    let initial_head = run_git(directory.path(), &["rev-parse", "HEAD"]);

    let output = run_git_flow(directory.path(), &["init", "--defaults", "--init"]);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        run_git(directory.path(), &["rev-parse", "main"]).stdout,
        initial_head.stdout
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Initialized empty Git repository"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert!(branch_exists(directory.path(), "develop"));
}

// Running from a subdirectory must resolve the outer repository and configure
// it, rather than create a nested repository. The root reported from both
// locations and the absence of a nested `.git` establish that outcome.
#[test]
fn init_from_subdirectory_uses_outer_repository() {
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
    let subdirectory = directory.path().join("nested");
    std::fs::create_dir(&subdirectory).expect("create nested directory");

    let output = run_git_flow(&subdirectory, &["init", "--defaults", "--init"]);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!subdirectory.join(".git").exists());
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert_eq!(
        run_git(&subdirectory, &["rev-parse", "--show-toplevel"]).stdout,
        run_git(directory.path(), &["rev-parse", "--show-toplevel"]).stdout
    );
}

// If creating branches requires an initial commit but no Git identity is
// available, the newly-created `.git` directory may remain, but no git-flow
// marker or base branch may be written. This preserves the upstream fail-fast
// ordering and leaves the failure reason actionable.
#[test]
fn missing_identity_after_init_leaves_no_flow_state() {
    let directory = tempfile::tempdir().expect("create invocation directory");

    let output = run_git_flow(directory.path(), &["init", "--defaults", "--init"]);
    assert_eq!(output.status.code(), Some(6));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("git user identity is not configured")
    );
    assert!(directory.path().join(".git").exists());
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
    assert!(!branch_exists(directory.path(), "main"));
    assert!(!branch_exists(directory.path(), "develop"));
}

// A non-local scope still permits the opt-in creation of a repository. The
// global file must receive configuration while the new repository's local
// config remains free of git-flow markers.
#[test]
fn init_with_global_scope_creates_repository_but_writes_globally() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &[
            "init",
            "--defaults",
            "--init",
            "--global",
            "--no-create-branches",
        ],
        &env,
    );
    assert!(
        output.status.success(),
        "global init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(directory.path().join(".git").exists());
    assert_eq!(
        file_config_value(directory.path(), &global_file, "gitflow.version"),
        "1.0"
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}
