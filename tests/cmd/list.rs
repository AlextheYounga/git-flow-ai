use super::support::{git, git_flow, initialize, repository};
use std::path;

fn start_topic(directory: &path::Path, branch_type: &str, name: &str) {
    let start = git_flow(directory, &[branch_type, "start", name, "--no-fetch"]);
    assert!(start.status.success(), "{branch_type} start failed: {}", String::from_utf8_lossy(&start.stderr));
}

// Listing must show every local branch for the requested topic type, strip
// only that type's configured prefix, and exclude base and other topic refs.
#[test]
fn lists_branches_for_the_requested_topic_type() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "my-feature");
    start_topic(directory.path(), "feature", "another-feature");
    start_topic(directory.path(), "release", "1.0.0");

    let listing = git_flow(directory.path(), &["feature", "list"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("Feature branches:\n"));
    assert!(output.lines().any(|line| line.starts_with("  my-feature  ")));
    assert!(output.lines().any(|line| line.starts_with("  another-feature  ")));
    assert!(!output.contains("1.0.0"));
    assert!(!output.contains("develop"));
}

// Release and hotfix listings use their own prefixes and headings, preserving
// version names without leaking branches from the other type.
#[test]
fn lists_release_and_hotfix_branches_separately() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "release", "1.0.0");
    start_topic(directory.path(), "hotfix", "1.0.1");

    let releases = git_flow(directory.path(), &["release", "list"]);
    assert!(releases.status.success());
    let output = String::from_utf8_lossy(&releases.stdout);
    assert!(output.contains("Release branches:\n"));
    assert!(output.lines().any(|line| line.starts_with("  1.0.0  ")));
    assert!(!output.contains("1.0.1"));

    let hotfixes = git_flow(directory.path(), &["hotfix", "list"]);
    assert!(hotfixes.status.success());
    let output = String::from_utf8_lossy(&hotfixes.stdout);
    assert!(output.contains("Hotfix branches:\n"));
    assert!(output.lines().any(|line| line.starts_with("  1.0.1  ")));
    assert!(!output.contains("1.0.0"));
}

// Listing follows customized prefixes from repository configuration, so the
// output remains useful when a project does not use feature/ branches.
#[test]
fn lists_branches_with_a_custom_prefix() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["config", "gitflow.branch.feature.prefix", "f/"]);
    start_topic(directory.path(), "feature", "my-feature");

    let listing = git_flow(directory.path(), &["feature", "list"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("Feature branches:\n"));
    assert!(output.lines().any(|line| line.starts_with("  my-feature  ")));
    assert!(!output.contains("f/my-feature"));
}

// An empty topic type is a successful query with an explicit result, rather
// than confusing absence of branches with an uninitialized or invalid type.
#[test]
fn reports_when_no_branches_exist() {
    let directory = repository();
    initialize(directory.path());

    let listing = git_flow(directory.path(), &["feature", "list"]);
    assert!(listing.status.success());
    assert_eq!(String::from_utf8_lossy(&listing.stdout), "No feature branches found\n");
}
