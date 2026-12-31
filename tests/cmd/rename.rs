use super::support::{branch_exists, config_value, git, git_flow, initialize, repository};

fn start_feature(directory: &std::path::Path, name: &str) {
    let start = git_flow(directory, &["feature", "start", name, "--no-fetch"]);
    assert!(
        start.status.success(),
        "feature start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
}

fn base_key(branch: &str) -> String {
    format!("gitflow.branch.{branch}.base")
}

// Renaming a topic branch moves the ref without losing its commits, so users
// can change branch identity without recreating or rebasing their work.
#[test]
fn renames_a_feature_branch_and_preserves_its_commit() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "old-feature");
    std::fs::write(directory.path().join("feature.txt"), "feature content")
        .expect("write feature content");
    git(directory.path(), &["add", "feature.txt"]);
    git(directory.path(), &["commit", "-m", "Add feature file"]);

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "old-feature", "new-feature"],
    );
    assert!(
        rename.status.success(),
        "rename failed: {}",
        String::from_utf8_lossy(&rename.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/old-feature"));
    assert!(branch_exists(directory.path(), "feature/new-feature"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["show", "feature/new-feature:feature.txt"]
            )
            .stdout
        )
        .trim(),
        "feature content"
    );
}

// Git keeps HEAD attached when the checked-out branch is renamed, and
// git-flow's recorded start point must move to the new branch key as well.
#[test]
fn renames_the_current_branch_and_moves_its_base_state() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "current-feature");

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "current-feature", "renamed-feature"],
    );
    assert!(rename.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/renamed-feature"
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/renamed-feature")).as_deref(),
        Some("develop")
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/current-feature")),
        None
    );
}

// The top-level alias derives the source name and type from the checked-out
// branch, while retaining nested path components in the destination.
#[test]
fn shorthand_renames_the_current_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "with/slashes-and-dashes");

    let rename = git_flow(directory.path(), &["rename", "new/with-slashes"]);
    let output = String::from_utf8_lossy(&rename.stdout);

    assert!(
        rename.status.success(),
        "shorthand rename failed: {}",
        String::from_utf8_lossy(&rename.stderr)
    );
    assert!(output.contains(
        "Renamed branch 'feature/with/slashes-and-dashes' to 'feature/new/with-slashes'"
    ));
    assert!(!branch_exists(
        directory.path(),
        "feature/with/slashes-and-dashes"
    ));
    assert!(branch_exists(directory.path(), "feature/new/with-slashes"));
}

// A missing source branch is reported before any per-branch state can be
// written under the requested destination name.
#[test]
fn rejects_a_missing_source_branch_without_creating_destination_state() {
    let directory = repository();
    initialize(directory.path());

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "nonexistent", "new-name"],
    );
    assert_eq!(rename.status.code(), Some(5));
    assert!(!branch_exists(directory.path(), "feature/new-name"));
    assert_eq!(
        config_value(directory.path(), &base_key("feature/new-name")),
        None
    );
}

// A destination collision must be rejected before either branch's state is
// changed, preventing the existing destination from inheriting the source base.
#[test]
fn rejects_a_destination_branch_that_already_exists() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "first-feature");
    start_feature(directory.path(), "second-feature");
    git(
        directory.path(),
        &[
            "config",
            "--local",
            &base_key("feature/second-feature"),
            "main",
        ],
    );

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "first-feature", "second-feature"],
    );
    assert_eq!(rename.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&rename.stderr)
            .contains("branch 'feature/second-feature' already exists")
    );
    assert!(branch_exists(directory.path(), "feature/first-feature"));
    assert_eq!(
        config_value(directory.path(), &base_key("feature/first-feature")).as_deref(),
        Some("develop")
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/second-feature")).as_deref(),
        Some("main")
    );
}

// Rename is guarded by the initialization boundary so default topic names
// cannot make an unconfigured repository appear ready for workflow operations.
#[test]
fn requires_git_flow_initialization() {
    let directory = repository();

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "old-name", "new-name"],
    );
    assert_eq!(rename.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rename.stderr).contains("git flow is not initialized"));
    assert!(!branch_exists(directory.path(), "feature/old-name"));
    assert!(!branch_exists(directory.path(), "feature/new-name"));
}
