use super::{
    integrate_support::{
        assert_success, branch_tip, clone_remote, commit_on, is_ancestor, merge_count, output_text,
        setup, tag_exists, tag_is_annotated,
    },
    support::{git, git_flow, repository_with_remote},
};

// A linear source branch fast-forwards its parent; the default auto-update
// brings the source branch back to the resulting parent tip without deleting either.
#[test]
fn fast_forwards_parent_and_keeps_source() {
    let directory = setup();
    let source_tip = commit_on(
        directory.path(),
        "develop",
        "change.txt",
        "source change\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "integrate");
    assert_eq!(branch_tip(directory.path(), "main"), source_tip);
    assert_eq!(branch_tip(directory.path(), "develop"), source_tip);
    assert_eq!(merge_count(directory.path(), "main"), 0);
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["tag", "--list"]).stdout)
            .trim()
            .is_empty()
    );
    assert!(super::support::branch_exists(directory.path(), "main"));
    assert!(super::support::branch_exists(directory.path(), "develop"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "main"
    );
}

// With no positional branch, integration uses the checked-out base branch and
// leaves the repository on its parent after the source changes land.
#[test]
fn uses_current_base_branch_when_name_is_omitted() {
    let directory = setup();
    let source_tip = commit_on(
        directory.path(),
        "develop",
        "change.txt",
        "source change\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate"]);
    assert_success(&integrated, "integrate current branch");
    assert_eq!(branch_tip(directory.path(), "main"), source_tip);
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "main"
    );
}

// Integrating an already synchronized source is a no-op and still leaves both
// configured base refs intact for subsequent workflow operations.
#[test]
fn succeeds_when_there_is_nothing_to_integrate() {
    let directory = setup();
    let parent_tip = branch_tip(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "no-op integrate");
    assert_eq!(branch_tip(directory.path(), "main"), parent_tip);
    assert!(super::support::branch_exists(directory.path(), "develop"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "main"
    );
}

// Tagging is independent of whether integration moved the parent; an explicit
// tag is annotated and points at the parent tip after the no-op.
#[test]
fn tags_parent_when_integration_is_a_noop() {
    let directory = setup();
    let integrated = git_flow(directory.path(), &["integrate", "develop", "--tag", "v1"]);
    assert_success(&integrated, "tag no-op integration");
    assert!(tag_exists(directory.path(), "v1"));
    assert!(tag_is_annotated(directory.path(), "v1"));
    assert_eq!(
        branch_tip(directory.path(), "v1^{commit}"),
        branch_tip(directory.path(), "main")
    );
}

// `--fetch` fast-forwards the local parent from its remote before integrating,
// so both the remote-only commit and source-only commit reach the parent.
#[test]
fn fetches_remote_parent_changes_before_integrating() {
    let (directory, remote) = repository_with_remote("origin");
    let clone = tempfile::tempdir().expect("create second clone parent");
    let second = clone.path().join("second");
    clone_remote(remote.path(), &second);
    let remote_commit = commit_on(
        &second,
        "main",
        "remote.txt",
        "remote change\n",
        "remote parent change",
    );
    git(&second, &["push", "origin", "main"]);
    let source_commit = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source change\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--fetch"]);
    assert_success(&integrated, "integrate with fetch");
    assert!(is_ancestor(directory.path(), &remote_commit, "main"));
    assert!(is_ancestor(directory.path(), &source_commit, "main"));
}

// A command-line no-fetch choice overrides configured fetching; stale remote
// history must not enter the local parent when the user explicitly opts out.
#[test]
fn no_fetch_overrides_configured_fetch() {
    let (directory, remote) = repository_with_remote("origin");
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.fetch", "true"],
    );
    let clone = tempfile::tempdir().expect("create second clone parent");
    let second = clone.path().join("second");
    clone_remote(remote.path(), &second);
    let remote_commit = commit_on(
        &second,
        "main",
        "remote.txt",
        "remote change\n",
        "remote parent change",
    );
    git(&second, &["push", "origin", "main"]);
    let source_commit = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source change\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--no-fetch"]);
    assert_success(&integrated, "integrate without fetch");
    assert!(!is_ancestor(directory.path(), &remote_commit, "main"));
    assert!(is_ancestor(directory.path(), &source_commit, "main"));
}

// Fetching a checked-out parent cannot update its branch ref; integrate stays
// nonfatal but reports the failed refresh rather than claiming it completed.
#[test]
fn reports_when_fetch_cannot_update_checked_out_parent() {
    let (directory, remote) = repository_with_remote("origin");
    let clone = tempfile::tempdir().expect("create second clone parent");
    let second = clone.path().join("second");
    clone_remote(remote.path(), &second);
    let remote_commit = commit_on(
        &second,
        "main",
        "remote.txt",
        "remote change\n",
        "remote parent change",
    );
    git(&second, &["push", "origin", "main"]);
    let source_commit = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source change\n",
        "source change",
    );
    git(directory.path(), &["checkout", "main"]);

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--fetch"]);
    assert_success(&integrated, "integrate despite checked-out parent fetch");
    let output = output_text(&integrated);
    assert!(
        output.contains("Warning"),
        "missing fetch warning: {output}"
    );
    assert!(!output.contains("Fetch completed"));
    assert!(is_ancestor(directory.path(), &source_commit, "main"));
    assert!(!is_ancestor(directory.path(), &remote_commit, "main"));
}

// The git-config truthy spelling `yes` enables integrate fetching when no CLI
// fetch flag is given, bringing remote parent history into the merge.
#[test]
fn honors_truthy_fetch_config() {
    let (directory, remote) = repository_with_remote("origin");
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.fetch", "yes"],
    );
    let clone = tempfile::tempdir().expect("create second clone parent");
    let second = clone.path().join("second");
    clone_remote(remote.path(), &second);
    let remote_commit = commit_on(
        &second,
        "main",
        "remote.txt",
        "remote change\n",
        "remote parent change",
    );
    git(&second, &["push", "origin", "main"]);
    let source_commit = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source change\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "integrate with configured fetch");
    assert!(is_ancestor(directory.path(), &remote_commit, "main"));
    assert!(is_ancestor(directory.path(), &source_commit, "main"));
}
