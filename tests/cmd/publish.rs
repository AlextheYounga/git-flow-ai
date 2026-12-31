use super::support::{
    branch_exists, git, git_flow, initialize, repository, repository_with_remote,
};

fn start_topic(directory: &std::path::Path, branch_type: &str, name: &str) {
    let start = git_flow(directory, &[branch_type, "start", name, "--no-fetch"]);
    assert!(
        start.status.success(),
        "{branch_type} start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
}

fn remote_branch_exists(directory: &std::path::Path, remote: &str, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    !git(directory, &["ls-remote", "--heads", remote, &reference])
        .stdout
        .is_empty()
}

// Publishing a named branch must push the configured topic ref and establish
// its upstream so later Git operations can use the remote-tracking relationship.
#[test]
fn publishes_a_named_feature_branch() {
    let (directory, _remote) = repository_with_remote("origin");
    start_topic(directory.path(), "feature", "my-feature");

    let publish = git_flow(directory.path(), &["feature", "publish", "my-feature"]);
    assert!(
        publish.status.success(),
        "publish failed: {}",
        String::from_utf8_lossy(&publish.stderr)
    );
    assert!(
        String::from_utf8_lossy(&publish.stdout)
            .contains("Successfully published 'feature/my-feature'")
    );
    assert!(remote_branch_exists(
        directory.path(),
        "origin",
        "feature/my-feature"
    ));
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["rev-parse", "--abbrev-ref", "feature/my-feature@{upstream}"]
            )
            .stdout
        )
        .trim(),
        "origin/feature/my-feature"
    );
}

// With no explicit name, publish is scoped to HEAD and only accepts a branch
// whose configured prefix matches the requested topic type.
#[test]
fn publishes_the_current_topic_branch() {
    let (directory, _remote) = repository_with_remote("origin");
    start_topic(directory.path(), "feature", "current-test");

    let publish = git_flow(directory.path(), &["feature", "publish"]);
    assert!(publish.status.success());
    assert!(
        String::from_utf8_lossy(&publish.stdout)
            .contains("Successfully published 'feature/current-test'")
    );
    assert!(remote_branch_exists(
        directory.path(),
        "origin",
        "feature/current-test"
    ));
}

// A configured branch type may publish only an existing local branch of that
// type; a wrong-type current branch and a missing named branch fail distinctly.
#[test]
fn rejects_wrong_type_current_branches_and_missing_local_branches() {
    let (directory, _remote) = repository_with_remote("origin");
    start_topic(directory.path(), "feature", "wrong-type");

    let wrong_type = git_flow(directory.path(), &["release", "publish"]);
    assert_eq!(wrong_type.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&wrong_type.stderr).contains("not a release branch"));

    let missing = git_flow(directory.path(), &["feature", "publish", "non-existent"]);
    assert_eq!(missing.status.code(), Some(5));
    assert!(
        String::from_utf8_lossy(&missing.stderr)
            .contains("local branch 'feature/non-existent' does not exist")
    );
}

// A published branch cannot be published again: the remote ref is checked
// after fetching so the error does not hide a duplicate behind a push failure.
#[test]
fn rejects_a_branch_that_already_exists_on_the_remote() {
    let (directory, _remote) = repository_with_remote("origin");
    start_topic(directory.path(), "feature", "duplicate");
    assert!(
        git_flow(directory.path(), &["feature", "publish", "duplicate"])
            .status
            .success()
    );

    let publish = git_flow(directory.path(), &["feature", "publish", "duplicate"]);
    assert_eq!(publish.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&publish.stderr)
            .contains("branch 'feature/duplicate' already exists on remote 'origin'")
    );
}

// The configured gitflow.origin remote owns the push destination, including
// when it is not the conventional name "origin".
#[test]
fn publishes_to_the_configured_remote() {
    let (directory, _remote) = repository_with_remote("upstream");
    git(directory.path(), &["config", "gitflow.origin", "upstream"]);
    start_topic(directory.path(), "feature", "custom-remote");

    let publish = git_flow(directory.path(), &["feature", "publish", "custom-remote"]);
    assert!(publish.status.success());
    assert!(String::from_utf8_lossy(&publish.stdout).contains("'upstream'"));
    assert!(remote_branch_exists(
        directory.path(),
        "upstream",
        "feature/custom-remote"
    ));
}

// Release and hotfix branches use the same publish flow while preserving their
// own configured prefixes on the remote.
#[test]
fn publishes_release_and_hotfix_branches() {
    let (directory, _remote) = repository_with_remote("origin");
    for (branch_type, name, branch) in [
        ("release", "1.0.0", "release/1.0.0"),
        ("hotfix", "1.0.1", "hotfix/1.0.1"),
    ] {
        start_topic(directory.path(), branch_type, name);
        let publish = git_flow(directory.path(), &[branch_type, "publish", name]);
        assert!(
            publish.status.success(),
            "{branch_type} publish failed: {}",
            String::from_utf8_lossy(&publish.stderr)
        );
        assert!(remote_branch_exists(directory.path(), "origin", branch));
    }
}

// Full branch names are accepted without doubling the configured prefix.
#[test]
fn publishes_a_full_branch_name_without_duplicating_its_prefix() {
    let (directory, _remote) = repository_with_remote("origin");
    start_topic(directory.path(), "feature", "full-name");

    let publish = git_flow(
        directory.path(),
        &["feature", "publish", "feature/full-name"],
    );
    assert!(publish.status.success());
    assert!(remote_branch_exists(
        directory.path(),
        "origin",
        "feature/full-name"
    ));
    assert!(!remote_branch_exists(
        directory.path(),
        "origin",
        "feature/feature/full-name"
    ));
}

// Publishing requires workflow initialization and a configured remote, but
// these failures leave any existing local branch untouched.
#[test]
fn requires_initialization_and_a_configured_remote() {
    let uninitialized = repository();
    let not_initialized = git_flow(
        uninitialized.path(),
        &["feature", "publish", "some-feature"],
    );
    assert_eq!(not_initialized.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&not_initialized.stderr).contains("git flow is not initialized")
    );

    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "no-remote");
    let no_remote = git_flow(directory.path(), &["feature", "publish", "no-remote"]);
    assert_eq!(no_remote.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&no_remote.stderr)
            .contains("No remote 'origin' configured. Cannot publish branch.")
    );
    assert!(branch_exists(directory.path(), "feature/no-remote"));
}
