use super::{
    finish_push_support::{
        branch_matches_remote, commits_ahead_of_remote, create_topic_commit, remote_branch_exists,
        remote_tag_exists, setup_classic_with_remote, setup_single_track_with_remote,
    },
    integrate_support::output_text,
    support::git_flow,
};

const PUSH_HEADER: &str = "Pushing to remote 'origin'...";
const MAIN_PUSH: &str = "  main -> origin/main";
const DEVELOP_PUSH: &str = "  develop -> origin/develop";
const RELEASE_TAG_PUSH: &str = "  1.0.0 (tag) -> origin";

// Finishing without push config or flags updates the local parent but leaves
// the remote untouched, preserving the opt-in publication contract.
#[test]
fn finish_does_not_push_by_default() {
    let (directory, _remote) = setup_single_track_with_remote();
    create_topic_commit(
        directory.path(),
        "feature",
        "login",
        "login.txt",
        "login content\n",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "login", "--no-fetch"],
    );

    assert!(
        finished.status.success(),
        "finish failed: {}",
        output_text(&finished)
    );
    assert!(commits_ahead_of_remote(directory.path(), "main") > 0);
    assert!(!output_text(&finished).contains(PUSH_HEADER));
}

// Explicit branch pushing publishes the integrated parent, never the source
// topic branch; requesting a tag push is harmless when feature finish creates
// no tag.
#[test]
fn push_publishes_single_track_parent_but_not_topic_or_missing_tag() {
    let (directory, _remote) = setup_single_track_with_remote();
    create_topic_commit(
        directory.path(),
        "feature",
        "login",
        "login.txt",
        "login content\n",
    );

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "login",
            "--push",
            "--pushtag",
            "--no-fetch",
        ],
    );

    assert!(
        finished.status.success(),
        "finish with push failed: {}",
        output_text(&finished)
    );
    assert!(branch_matches_remote(directory.path(), "main"));
    assert!(output_text(&finished).contains(PUSH_HEADER));
    assert!(output_text(&finished).contains(MAIN_PUSH));
    assert!(!output_text(&finished).contains("(tag)"));
    assert!(!remote_branch_exists(directory.path(), "feature/login"));
}

// A classic release pushes its parent, each auto-updated child once, and then
// its created tag; remote refs and output order establish the whole sequence.
#[test]
fn release_pushes_parent_children_and_tag_in_order() {
    let (directory, _remote) = setup_classic_with_remote();
    create_topic_commit(
        directory.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );

    let finished = git_flow(
        directory.path(),
        &["release", "finish", "1.0.0", "--push", "--no-fetch"],
    );
    let output = output_text(&finished);

    assert!(
        finished.status.success(),
        "release finish with push failed: {output}"
    );
    assert!(branch_matches_remote(directory.path(), "main"));
    assert!(branch_matches_remote(directory.path(), "develop"));
    assert!(remote_tag_exists(directory.path(), "1.0.0"));
    let main_index = output.find(MAIN_PUSH).expect("main push line");
    let develop_index = output.find(DEVELOP_PUSH).expect("develop push line");
    let tag_index = output.find(RELEASE_TAG_PUSH).expect("tag push line");
    assert!(main_index < develop_index && develop_index < tag_index);
    assert_eq!(output.matches(MAIN_PUSH).count(), 1);
}

// Branch and tag publication are independent: branch-only pushes omit the
// release tag, while tag-only publication leaves both integrated branches local.
#[test]
fn branch_and_tag_push_flags_are_independent() {
    let (branches, _remote) = setup_classic_with_remote();
    create_topic_commit(
        branches.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let pushed_branches = git_flow(
        branches.path(),
        &[
            "release",
            "finish",
            "1.0.0",
            "--push",
            "--no-pushtag",
            "--no-fetch",
        ],
    );
    assert!(
        pushed_branches.status.success(),
        "branch-only push failed: {}",
        output_text(&pushed_branches)
    );
    assert!(branch_matches_remote(branches.path(), "main"));
    assert!(branch_matches_remote(branches.path(), "develop"));
    assert!(!remote_tag_exists(branches.path(), "1.0.0"));

    let (tag, _remote) = setup_classic_with_remote();
    create_topic_commit(
        tag.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let pushed_tag = git_flow(
        tag.path(),
        &["release", "finish", "1.0.0", "--pushtag", "--no-fetch"],
    );
    assert!(
        pushed_tag.status.success(),
        "tag-only push failed: {}",
        output_text(&pushed_tag)
    );
    assert!(remote_tag_exists(tag.path(), "1.0.0"));
    assert!(commits_ahead_of_remote(tag.path(), "main") > 0);
    assert!(commits_ahead_of_remote(tag.path(), "develop") > 0);
    assert!(!output_text(&pushed_tag).contains(MAIN_PUSH));
    assert!(!output_text(&pushed_tag).contains(DEVELOP_PUSH));
}
