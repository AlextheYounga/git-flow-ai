use super::{
    integrate_support::{output_text, setup},
    support::{branch_exists, git, git_flow},
};

// The top-level delete alias derives the topic type from an explicitly
// prefixed branch name and delegates ordinary merged-branch safety to Git.
#[test]
fn delete_shorthand_deletes_named_prefixed_topic_branch() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "test-delete", "--no-fetch", "--no-note"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    git(directory.path(), &["checkout", "develop"]);

    let deleted = git_flow(
        directory.path(),
        &["delete", "feature/test-delete", "--no-fetch"],
    );
    let output = output_text(&deleted);

    assert!(
        deleted.status.success(),
        "shorthand delete failed: {output}"
    );
    assert!(output.contains("Deleted branch feature/test-delete"));
    assert!(!branch_exists(directory.path(), "feature/test-delete"));
}
