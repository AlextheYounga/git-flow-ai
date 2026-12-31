use std::{
    ffi::OsStr,
    path::Path,
    process::{Command, Output},
};

fn command(program: &OsStr, directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(directory);
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG") {
            command.env_remove(key.as_ref());
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_SYSTEM", null_device());
    command
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn git(directory: &Path, args: &[&str]) -> Output {
    let output = command(OsStr::new("git"), directory, args)
        .output()
        .expect("run Git command");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn git_flow(directory: &Path, args: &[&str]) -> Output {
    command(OsStr::new(env!("CARGO_BIN_EXE_git-flow")), directory, args)
        .output()
        .expect("run git-flow command")
}

fn repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("create repository directory");
    git(directory.path(), &["init", "--initial-branch=main"]);
    git(directory.path(), &["config", "user.name", "Test User"]);
    git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    std::fs::write(directory.path().join("README.md"), "# Test repository")
        .expect("write initial file");
    git(directory.path(), &["add", "README.md"]);
    git(directory.path(), &["commit", "-m", "Initial commit"]);
    directory
}

fn initialize(directory: &Path) {
    let output = git_flow(directory, &["init", "--defaults"]);
    assert!(
        output.status.success(),
        "git-flow init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn branch_exists(directory: &Path, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    command(
        OsStr::new("git"),
        directory,
        &["show-ref", "--verify", "--quiet", &reference],
    )
    .status()
    .expect("check branch ref")
    .success()
}

// Starting a topic branch must use its configured start point, check out the
// new branch, and persist that start point so later finish operations can
// recover the workflow relationship.
#[test]
fn starts_feature_branch_from_configured_start_point() {
    let directory = repository();
    initialize(directory.path());

    let start = git_flow(
        directory.path(),
        &["feature", "start", "my-feature", "--no-fetch"],
    );
    assert!(
        start.status.success(),
        "feature start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(
        String::from_utf8_lossy(&start.stdout)
            .contains("Created branch 'feature/my-feature' from 'develop'")
    );
    assert!(branch_exists(directory.path(), "feature/my-feature"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "develop"]).stdout).trim(),
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "feature/my-feature"]).stdout
        )
        .trim()
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.feature/my-feature.base"
                ]
            )
            .stdout
        )
        .trim(),
        "develop"
    );
}

// Different topic types retain their configured prefixes and start points;
// release starts from develop while hotfix starts from main.
#[test]
fn uses_each_topic_types_configured_start_point() {
    let directory = repository();
    initialize(directory.path());

    for (branch_type, name, expected_branch, expected_base) in [
        ("release", "1.0.0", "release/1.0.0", "develop"),
        ("hotfix", "1.0.1", "hotfix/1.0.1", "main"),
    ] {
        let start = git_flow(
            directory.path(),
            &[branch_type, "start", name, "--no-fetch"],
        );
        assert!(
            start.status.success(),
            "{branch_type} start failed: {}",
            String::from_utf8_lossy(&start.stderr)
        );
        assert!(branch_exists(directory.path(), expected_branch));
        assert_eq!(
            String::from_utf8_lossy(
                &git(
                    directory.path(),
                    &[
                        "config",
                        "--local",
                        "--get",
                        &format!("gitflow.branch.{expected_branch}.base")
                    ]
                )
                .stdout
            )
            .trim(),
            expected_base
        );
    }
}

// Repeating a successful start must return the branch-exists contract without
// moving or replacing the existing ref.
#[test]
fn rejects_an_existing_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    let first = git_flow(
        directory.path(),
        &["feature", "start", "same-name", "--no-fetch"],
    );
    assert!(first.status.success());
    let original =
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "feature/same-name"]).stdout)
            .trim()
            .to_owned();

    let duplicate = git_flow(
        directory.path(),
        &["feature", "start", "same-name", "--no-fetch"],
    );
    assert_eq!(duplicate.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&duplicate.stderr)
            .contains("Error: branch 'feature/same-name' already exists")
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "feature/same-name"]).stdout)
            .trim(),
        original
    );
}

// A configured start point that no longer resolves must fail before creating a
// branch, rather than silently basing work on the currently checked-out branch.
#[test]
fn rejects_a_missing_start_point_without_creating_the_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "main"]);
    git(directory.path(), &["branch", "-D", "develop"]);

    let start = git_flow(
        directory.path(),
        &["feature", "start", "no-base", "--no-fetch"],
    );
    assert_eq!(start.status.code(), Some(5));
    assert!(
        String::from_utf8_lossy(&start.stderr)
            .contains("Error: start point branch 'develop' does not exist")
    );
    assert!(!branch_exists(directory.path(), "feature/no-base"));
}

// Empty names are rejected at the command boundary so no malformed branch ref
// or Git error can replace the actionable workflow error.
#[test]
fn rejects_an_empty_branch_name() {
    let directory = repository();
    initialize(directory.path());

    let start = git_flow(directory.path(), &["feature", "start", "", "--no-fetch"]);
    assert_eq!(start.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&start.stderr).contains("branch name cannot be empty"));
    assert!(!branch_exists(directory.path(), "feature/"));
}

// Topic commands are still registered before initialization, but executing
// them must not create branches or implicitly initialize workflow config.
#[test]
fn requires_git_flow_initialization() {
    let directory = repository();

    let start = git_flow(
        directory.path(),
        &["feature", "start", "not-initialized", "--no-fetch"],
    );
    assert_eq!(start.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&start.stderr).contains("git flow is not initialized"));
    assert!(!branch_exists(directory.path(), "feature/not-initialized"));
}

// Fetch-on-start remains the default, but a missing remote is skipped silently;
// local repositories can still create a branch from their configured base.
#[test]
fn skips_default_fetch_silently_when_no_remote_is_configured() {
    let directory = repository();
    initialize(directory.path());

    let start = git_flow(directory.path(), &["feature", "start", "without-remote"]);
    assert!(start.status.success());
    assert!(!String::from_utf8_lossy(&start.stdout).contains("Fetching from"));
    assert!(
        !String::from_utf8_lossy(&start.stderr).contains("does not appear to be a git repository")
    );
    assert!(branch_exists(directory.path(), "feature/without-remote"));
}

// Explicit fetch configuration can opt out of the default even when a remote
// exists, and branch creation remains independent of that network operation.
#[test]
fn fetch_false_configuration_skips_an_existing_remote() {
    let directory = repository();
    initialize(directory.path());
    let remote = tempfile::tempdir().expect("create bare remote directory");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    let remote_path = remote.path().to_str().expect("UTF-8 temporary path");
    git(directory.path(), &["remote", "add", "origin", remote_path]);
    git(
        directory.path(),
        &["push", "-u", "origin", "main", "develop"],
    );
    git(
        directory.path(),
        &["config", "gitflow.feature.start.fetch", "false"],
    );

    let start = git_flow(
        directory.path(),
        &["feature", "start", "configured-no-fetch"],
    );
    assert!(start.status.success());
    assert!(!String::from_utf8_lossy(&start.stdout).contains("Fetching from"));
    assert!(branch_exists(
        directory.path(),
        "feature/configured-no-fetch"
    ));
}

// The command-line fetch flag has highest precedence: it must perform a
// successful fetch even when the branch-type config explicitly disables it.
#[test]
fn fetch_flag_overrides_false_configuration() {
    let directory = repository();
    initialize(directory.path());
    let remote = tempfile::tempdir().expect("create bare remote directory");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    let remote_path = remote.path().to_str().expect("UTF-8 temporary path");
    git(directory.path(), &["remote", "add", "origin", remote_path]);
    git(
        directory.path(),
        &["push", "-u", "origin", "main", "develop"],
    );
    git(
        directory.path(),
        &["config", "gitflow.feature.start.fetch", "false"],
    );

    let start = git_flow(
        directory.path(),
        &["feature", "start", "forced-fetch", "--fetch"],
    );
    assert!(start.status.success());
    assert!(String::from_utf8_lossy(&start.stdout).contains("Fetching from origin..."));
    assert!(String::from_utf8_lossy(&start.stderr).is_empty());
    assert!(branch_exists(directory.path(), "feature/forced-fetch"));
}

// Fetch failures are warnings rather than a gate for starting from a locally
// available base; the branch remains available for the user to proceed.
#[test]
fn warns_but_creates_the_branch_when_fetch_fails() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["remote", "add", "origin", "missing-remote-repository"],
    );

    let start = git_flow(
        directory.path(),
        &["feature", "start", "unreachable-remote"],
    );
    assert!(start.status.success());
    assert!(String::from_utf8_lossy(&start.stdout).contains("Fetching from origin..."));
    assert!(
        String::from_utf8_lossy(&start.stderr)
            .contains("Warning: failed to fetch from remote 'origin'")
    );
    assert!(branch_exists(
        directory.path(),
        "feature/unreachable-remote"
    ));
}
