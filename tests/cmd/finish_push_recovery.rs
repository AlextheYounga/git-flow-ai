use super::{
    finish_push_support::{
        branch_matches_remote, create_topic_commit, remote_tag_exists, setup_classic_with_remote,
        setup_single_track_with_remote,
    },
    integrate_support::{branch_tip, merge_state_path, output_text},
    support::{allow_unsafe_merge, branch_exists, git, git_flow},
};

// Pushes happen only after a resumed finish completes local merge, tag, and
// child updates; the initial conflict must leave remote refs untouched.
#[test]
fn configured_push_runs_after_finish_continuation() {
    let (directory, _remote) = setup_classic_with_remote();
    allow_unsafe_merge(directory.path());
    git(
        directory.path(),
        &["config", "gitflow.release.finish.push", "true"],
    );
    create_topic_commit(
        directory.path(),
        "release",
        "1.0.0",
        "conflict.txt",
        "release version\n",
    );
    git(directory.path(), &["checkout", "main"]);
    std::fs::write(directory.path().join("conflict.txt"), "main version\n")
        .expect("write conflicting parent content");
    git(directory.path(), &["add", "conflict.txt"]);
    git(directory.path(), &["commit", "-m", "Main conflict"]);
    git(directory.path(), &["checkout", "release/1.0.0"]);

    let conflicted = git_flow(
        directory.path(),
        &["release", "finish", "1.0.0", "--no-fetch"],
    );
    assert_eq!(
        conflicted.status.code(),
        Some(3),
        "expected merge conflict: {}",
        output_text(&conflicted)
    );
    assert!(!output_text(&conflicted).contains("Pushing to remote"));
    assert!(!remote_tag_exists(directory.path(), "1.0.0"));
    assert!(merge_state_path(directory.path()).exists());

    std::fs::write(directory.path().join("conflict.txt"), "resolved version\n")
        .expect("resolve release conflict");
    git(directory.path(), &["add", "conflict.txt"]);
    let continued = git_flow(directory.path(), &["release", "finish", "--continue"]);
    assert!(
        continued.status.success(),
        "finish continuation failed: {}",
        output_text(&continued)
    );
    assert!(branch_matches_remote(directory.path(), "main"));
    assert!(branch_matches_remote(directory.path(), "develop"));
    assert!(remote_tag_exists(directory.path(), "1.0.0"));
    assert!(!merge_state_path(directory.path()).exists());
}

// A rejected non-fast-forward push reports an error but does not undo the
// already completed local finish, which has deleted the topic and cleared state.
#[test]
fn rejected_push_leaves_local_finish_complete() {
    let (directory, remote) = setup_single_track_with_remote();
    create_topic_commit(
        directory.path(),
        "feature",
        "login",
        "login.txt",
        "login content\n",
    );

    let clone = tempfile::tempdir().expect("create remote clone");
    git(
        clone.path(),
        &[
            "clone",
            remote.path().to_str().expect("UTF-8 remote path"),
            ".",
        ],
    );
    git(clone.path(), &["config", "user.name", "Test User"]);
    git(clone.path(), &["config", "user.email", "test@example.com"]);
    std::fs::write(clone.path().join("remote.txt"), "remote-only change\n")
        .expect("write remote-only commit");
    git(clone.path(), &["add", "remote.txt"]);
    git(clone.path(), &["commit", "-m", "Remote-only commit"]);
    git(clone.path(), &["push", "origin", "main"]);

    let rejected = git_flow(
        directory.path(),
        &["feature", "finish", "login", "--push", "--no-fetch"],
    );
    let output = output_text(&rejected).to_ascii_lowercase();

    assert!(!rejected.status.success());
    assert!(
        output.contains("reject") || output.contains("fast-forward"),
        "expected push rejection, got: {output}"
    );
    assert!(!branch_exists(directory.path(), "feature/login"));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(
        branch_tip(directory.path(), "main"),
        branch_tip(directory.path(), "HEAD")
    );
    assert!(
        git(directory.path(), &["show", "main:login.txt"])
            .status
            .success()
    );
}
