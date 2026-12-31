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

fn repository_with_remote(remote_name: &str) -> (tempfile::TempDir, tempfile::TempDir) {
    let directory = repository();
    initialize(directory.path());
    let remote = tempfile::tempdir().expect("create bare remote directory");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    let remote_path = remote.path().to_str().expect("UTF-8 temporary path");
    git(
        directory.path(),
        &["remote", "add", remote_name, remote_path],
    );
    git(
        directory.path(),
        &["push", "-u", remote_name, "main", "develop"],
    );
    (directory, remote)
}

fn publish_topic_branch(
    directory: &Path,
    remote: &str,
    branch_type: &str,
    name: &str,
    branch: &str,
) {
    let start = git_flow(directory, &[branch_type, "start", name, "--no-fetch"]);
    assert!(
        start.status.success(),
        "{branch_type} start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    git(directory, &["push", remote, branch]);
    git(directory, &["checkout", "develop"]);
    git(directory, &["branch", "-D", branch]);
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

// Tracking a remote topic branch must fetch it, create and check out a local
// branch, and configure the matching remote-tracking ref as its upstream.
#[test]
fn tracks_a_remote_feature_branch() {
    let (directory, _remote) = repository_with_remote("origin");
    publish_topic_branch(
        directory.path(),
        "origin",
        "feature",
        "remote-feature",
        "feature/remote-feature",
    );

    let track = git_flow(directory.path(), &["feature", "track", "remote-feature"]);
    assert!(
        track.status.success(),
        "feature track failed: {}",
        String::from_utf8_lossy(&track.stderr)
    );
    assert!(
        String::from_utf8_lossy(&track.stdout).contains("Successfully created tracking branch")
    );
    assert!(branch_exists(directory.path(), "feature/remote-feature"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/remote-feature"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &[
                    "rev-parse",
                    "--abbrev-ref",
                    "feature/remote-feature@{upstream}"
                ]
            )
            .stdout
        )
        .trim(),
        "origin/feature/remote-feature"
    );
}

// A caller may provide either the short topic name or its fully prefixed ref;
// tracking must normalize both forms without creating a doubled prefix.
#[test]
fn accepts_a_full_branch_name_without_adding_the_prefix_twice() {
    let (directory, _remote) = repository_with_remote("origin");
    publish_topic_branch(
        directory.path(),
        "origin",
        "feature",
        "full-name",
        "feature/full-name",
    );

    let track = git_flow(directory.path(), &["feature", "track", "feature/full-name"]);
    assert!(track.status.success());
    assert!(branch_exists(directory.path(), "feature/full-name"));
    assert!(!branch_exists(
        directory.path(),
        "feature/feature/full-name"
    ));
}

// Release and hotfix topic definitions can be tracked through the same command
// while retaining their own configured branch prefixes.
#[test]
fn tracks_release_and_hotfix_branches() {
    let (directory, _remote) = repository_with_remote("origin");
    for (branch_type, name, branch) in [
        ("release", "1.0.0", "release/1.0.0"),
        ("hotfix", "1.0.1", "hotfix/1.0.1"),
    ] {
        publish_topic_branch(directory.path(), "origin", branch_type, name, branch);
        let track = git_flow(directory.path(), &[branch_type, "track", name]);
        assert!(
            track.status.success(),
            "{branch_type} track failed: {}",
            String::from_utf8_lossy(&track.stderr)
        );
        assert!(branch_exists(directory.path(), branch));
    }
}

// Local branch existence is checked before fetching or creating a tracking
// branch, preserving the existing branch and returning its stable error code.
#[test]
fn rejects_tracking_a_branch_that_already_exists_locally() {
    let (directory, _remote) = repository_with_remote("origin");
    let start = git_flow(
        directory.path(),
        &["feature", "start", "existing", "--no-fetch"],
    );
    assert!(start.status.success());
    git(directory.path(), &["push", "origin", "feature/existing"]);

    let track = git_flow(directory.path(), &["feature", "track", "existing"]);
    assert_eq!(track.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&track.stderr)
            .contains("Error: branch 'feature/existing' already exists")
    );
}

// A configured remote with no matching branch is different from a missing
// remote and must not create a local branch with an unrelated start point.
#[test]
fn rejects_a_branch_that_is_not_present_on_the_remote() {
    let (directory, _remote) = repository_with_remote("origin");

    let track = git_flow(directory.path(), &["feature", "track", "non-existent"]);
    assert_eq!(track.status.code(), Some(5));
    assert!(
        String::from_utf8_lossy(&track.stderr)
            .contains("branch 'feature/non-existent' not found on remote 'origin'")
    );
    assert!(!branch_exists(directory.path(), "feature/non-existent"));
}

// A valid local repository without the configured remote must fail explicitly,
// rather than attempting a fetch with an invalid repository name.
#[test]
fn reports_when_the_configured_remote_is_missing() {
    let directory = repository();
    initialize(directory.path());

    let track = git_flow(directory.path(), &["feature", "track", "some-feature"]);
    assert_eq!(track.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&track.stderr)
            .contains("No remote 'origin' configured. Cannot track branch.")
    );
}

// The configured remote name, not a hard-coded origin, owns fetch and upstream
// setup for tracking branches.
#[test]
fn tracks_from_the_configured_remote() {
    let (directory, _remote) = repository_with_remote("upstream");
    git(directory.path(), &["config", "gitflow.origin", "upstream"]);
    publish_topic_branch(
        directory.path(),
        "upstream",
        "feature",
        "custom-remote",
        "feature/custom-remote",
    );

    let track = git_flow(directory.path(), &["feature", "track", "custom-remote"]);
    assert!(track.status.success());
    assert!(String::from_utf8_lossy(&track.stdout).contains("upstream"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &[
                    "rev-parse",
                    "--abbrev-ref",
                    "feature/custom-remote@{upstream}"
                ]
            )
            .stdout
        )
        .trim(),
        "upstream/feature/custom-remote"
    );
}

// Tracking stays behind the initialization boundary so it cannot create
// workflow branches before the user has configured branch types.
#[test]
fn requires_git_flow_initialization() {
    let directory = repository();

    let track = git_flow(directory.path(), &["feature", "track", "some-feature"]);
    assert_eq!(track.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&track.stderr).contains("git flow is not initialized"));
}

// Empty names get the workflow-specific validation error before remote checks
// so users do not see an unrelated missing-remote failure.
#[test]
fn rejects_an_empty_branch_name() {
    let directory = repository();
    initialize(directory.path());

    let track = git_flow(directory.path(), &["feature", "track", ""]);
    assert_eq!(track.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&track.stderr).contains("branch name cannot be empty"));
}
