use super::support::{branch_exists, git, git_flow, initialize, repository};

// Checkout must switch to the exact topic branch selected by its configured
// prefix, without creating or changing unrelated branch refs.
#[test]
fn checks_out_a_topic_branch_by_name() {
    let directory = repository();
    initialize(directory.path());
    let start = git_flow(
        directory.path(),
        &["feature", "start", "test-feature", "--no-fetch"],
    );
    assert!(start.status.success());
    git(directory.path(), &["checkout", "develop"]);

    let checkout = git_flow(directory.path(), &["feature", "checkout", "test-feature"]);
    assert!(
        checkout.status.success(),
        "checkout failed: {}",
        String::from_utf8_lossy(&checkout.stderr)
    );
    assert!(branch_exists(directory.path(), "feature/test-feature"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/test-feature"
    );
}

// A unique prefix selects one branch, while a prefix shared by multiple topic
// refs fails rather than choosing an arbitrary match.
#[test]
fn checks_out_by_unique_prefix_and_rejects_ambiguous_prefixes() {
    let directory = repository();
    initialize(directory.path());
    for name in ["test1-feature", "test2-feature"] {
        let start = git_flow(directory.path(), &["feature", "start", name, "--no-fetch"]);
        assert!(start.status.success());
    }
    git(directory.path(), &["checkout", "develop"]);

    let unique = git_flow(directory.path(), &["feature", "checkout", "test1"]);
    assert!(unique.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/test1-feature"
    );

    let ambiguous = git_flow(directory.path(), &["feature", "checkout", "test"]);
    assert!(!ambiguous.status.success());
    assert!(
        String::from_utf8_lossy(&ambiguous.stderr)
            .contains("ambiguous branch name 'test' matches multiple branches")
    );
}

// Omitting the name is the branch discovery path; it should list only local
// branches matching the configured topic prefix and show their short names.
#[test]
fn lists_available_topic_branches_when_no_name_is_given() {
    let directory = repository();
    initialize(directory.path());
    for name in ["first", "second"] {
        let start = git_flow(directory.path(), &["feature", "start", name, "--no-fetch"]);
        assert!(start.status.success());
    }

    let listing = git_flow(directory.path(), &["feature", "checkout"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("Available feature branches:"));
    assert!(output.contains("  first"));
    assert!(output.contains("  second"));
    assert!(!output.contains("  develop"));
}

// The diagnostic flag exposes the exact Git checkout being run, while the
// resulting branch switch remains the same product behavior.
#[test]
fn prints_the_git_command_when_requested() {
    let directory = repository();
    initialize(directory.path());
    let start = git_flow(
        directory.path(),
        &["feature", "start", "show-command", "--no-fetch"],
    );
    assert!(start.status.success());
    git(directory.path(), &["checkout", "develop"]);

    let checkout = git_flow(
        directory.path(),
        &["feature", "checkout", "--showcommands", "show-command"],
    );
    assert!(checkout.status.success());
    assert!(
        String::from_utf8_lossy(&checkout.stdout).contains("$ git checkout feature/show-command")
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/show-command"
    );
}

// A missing topic ref must fail instead of silently checking out the base or
// another similarly named branch.
#[test]
fn rejects_a_missing_topic_branch() {
    let directory = repository();
    initialize(directory.path());

    let checkout = git_flow(directory.path(), &["feature", "checkout", "missing-topic"]);
    assert_eq!(checkout.status.code(), Some(5));
    assert!(
        String::from_utf8_lossy(&checkout.stderr)
            .contains("start point branch 'feature/missing-topic' does not exist")
    );
}
