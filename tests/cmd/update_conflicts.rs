use super::{
    support::git,
    update_support::{
        branch_tip, git_command, merge_in_progress, merge_state_path, output_text,
        rebase_in_progress, setup_base_update_conflict, setup_topic_update_conflict,
    },
};

// A resolved merge conflict can be continued through the workflow command; it
// commits the update, keeps the topic branch, and leaves its parent unchanged.
#[test]
fn continues_a_merge_strategy_update_after_resolution() {
    let directory = setup_topic_update_conflict("merge");
    let parent_tip = branch_tip(directory.path(), "develop");
    std::fs::write(directory.path().join("conflict.txt"), "resolved\n").expect("resolve conflict");
    git(directory.path(), &["add", "conflict.txt"]);

    let continued =
        super::support::git_flow(directory.path(), &["feature", "update", "--continue", "x"]);
    assert!(
        continued.status.success(),
        "continue failed: {}",
        output_text(&continued)
    );
    assert!(!merge_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "develop"), parent_tip);
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/x"
    );
    assert!(
        git_command(
            directory.path(),
            &["merge-base", "--is-ancestor", "develop", "feature/x"]
        )
        .status
        .success()
    );
}

// Aborting a conflicted merge restores the topic and parent refs and clears
// both Git's in-progress state and git-flow's saved continuation record.
#[test]
fn aborts_a_merge_strategy_update_without_changing_branch_tips() {
    let directory = setup_topic_update_conflict("merge");
    let feature_tip = branch_tip(directory.path(), "feature/x");
    let parent_tip = branch_tip(directory.path(), "develop");

    let aborted =
        super::support::git_flow(directory.path(), &["feature", "update", "--abort", "x"]);
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert!(!merge_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "feature/x"), feature_tip);
    assert_eq!(branch_tip(directory.path(), "develop"), parent_tip);
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/x"
    );
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["status", "--porcelain"]).stdout)
            .trim()
            .is_empty()
    );
}

// A resolved rebase conflict resumes the Git rebase and returns the topic to
// its named branch after replaying its commit on the configured parent.
#[test]
fn continues_a_rebase_strategy_update_after_resolution() {
    let directory = setup_topic_update_conflict("rebase");
    std::fs::write(directory.path().join("conflict.txt"), "resolved\n").expect("resolve conflict");
    git(directory.path(), &["add", "conflict.txt"]);

    let continued =
        super::support::git_flow(directory.path(), &["feature", "update", "--continue", "x"]);
    assert!(
        continued.status.success(),
        "continue failed: {}",
        output_text(&continued)
    );
    assert!(!rebase_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/x"
    );
    assert!(
        git_command(
            directory.path(),
            &["merge-base", "--is-ancestor", "develop", "feature/x"]
        )
        .status
        .success()
    );
}

// If a later replayed commit conflicts, continuation must retain the original
// state and live rebase so resolving the next file can be attempted safely.
#[test]
fn keeps_a_reconflicted_rebase_resumable() {
    use super::support::{git_flow, initialize, repository};
    use super::update_support::{commit_file, start_topic};

    let directory = repository();
    initialize(directory.path());
    super::support::allow_unsafe_merge(directory.path());
    start_topic(directory.path(), "feature", "x");
    commit_file(
        directory.path(),
        "feature/x",
        "a.txt",
        "feature a\n",
        "feature a",
    );
    commit_file(
        directory.path(),
        "feature/x",
        "b.txt",
        "feature b\n",
        "feature b",
    );
    commit_file(
        directory.path(),
        "develop",
        "a.txt",
        "develop a\n",
        "develop a",
    );
    commit_file(
        directory.path(),
        "develop",
        "b.txt",
        "develop b\n",
        "develop b",
    );
    git(directory.path(), &["checkout", "feature/x"]);

    let started = git_flow(directory.path(), &["feature", "update", "x"]);
    assert_eq!(started.status.code(), Some(3));
    assert!(rebase_in_progress(directory.path()));
    let state_path = merge_state_path(directory.path());
    let state_before = std::fs::read(&state_path).expect("read saved update state");

    std::fs::write(directory.path().join("a.txt"), "resolved a\n").expect("resolve first conflict");
    git(directory.path(), &["add", "a.txt"]);
    let continued = git_flow(directory.path(), &["feature", "update", "--continue", "x"]);
    assert_eq!(continued.status.code(), Some(3));
    assert!(output_text(&continued).contains("unresolved conflicts"));
    assert!(rebase_in_progress(directory.path()));
    assert_eq!(
        std::fs::read(&state_path).expect("read retained update state"),
        state_before
    );
}

// Aborting a conflicted rebase restores the original topic tip and clears the
// operation state instead of leaving the branch detached or partially replayed.
#[test]
fn aborts_a_rebase_strategy_update() {
    let directory = setup_topic_update_conflict("rebase");
    let feature_tip = branch_tip(directory.path(), "feature/x");

    let aborted =
        super::support::git_flow(directory.path(), &["feature", "update", "--abort", "x"]);
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert!(!rebase_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "feature/x"), feature_tip);
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/x"
    );
}

// Top-level update owns base-branch conflicts too, so users can resolve and
// continue the same operation without changing to a topic-specific command.
#[test]
fn continues_a_top_level_base_branch_update() {
    let directory = setup_base_update_conflict();
    let main_tip = branch_tip(directory.path(), "main");
    std::fs::write(directory.path().join("conflict.txt"), "resolved\n").expect("resolve conflict");
    git(directory.path(), &["add", "conflict.txt"]);

    let continued = super::support::git_flow(directory.path(), &["update", "--continue"]);
    assert!(
        continued.status.success(),
        "continue failed: {}",
        output_text(&continued)
    );
    assert!(!merge_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "main"), main_tip);
    assert!(
        git_command(
            directory.path(),
            &["merge-base", "--is-ancestor", "main", "develop"]
        )
        .status
        .success()
    );
}

// Top-level abort rolls back a base update conflict and removes its resumable
// state, just as the typed topic command does for a topic branch.
#[test]
fn aborts_a_top_level_base_branch_update() {
    let directory = setup_base_update_conflict();
    let develop_tip = branch_tip(directory.path(), "develop");

    let aborted = super::support::git_flow(directory.path(), &["update", "--abort"]);
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert!(!merge_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "develop"), develop_tip);
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "develop"
    );
}
