use super::{
    support::{git, git_flow, initialize, repository},
    update_support::{
        begin_topic_update_conflict, branch_tip, merge_in_progress, merge_state_path, output_text,
        setup_base_update_conflict, setup_topic_conflict,
    },
};

// Abort without an active update is intentionally harmless and must not leave
// an empty continuation record behind.
#[test]
fn abort_without_an_in_progress_update_is_a_no_op() {
    let directory = repository();
    initialize(directory.path());

    let aborted = git_flow(directory.path(), &["update", "--abort"]);
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert!(!merge_state_path(directory.path()).exists());
}

// Continue without an active Git merge/rebase is an error with the workflow's
// merge-operation exit code, rather than a misleading successful no-op.
#[test]
fn continue_without_an_in_progress_update_fails() {
    let directory = repository();
    initialize(directory.path());

    let continued = git_flow(directory.path(), &["update", "--continue"]);
    assert_eq!(continued.status.code(), Some(3));
    assert!(output_text(&continued).contains("no merge in progress"));
}

// A topic conflict state records enough branch identity and strategy to resume
// the correct update after the initial command has exited.
#[test]
fn saves_self_describing_topic_update_state() {
    let directory = setup_topic_conflict("merge");
    git(directory.path(), &["checkout", "feature/x"]);
    begin_topic_update_conflict(directory.path(), &["feature", "update", "x"]);

    let state =
        std::fs::read_to_string(merge_state_path(directory.path())).expect("read update state");
    for field in [
        r#""action":"update""#,
        r#""branchType":"feature""#,
        r#""fullBranchName":"feature/x""#,
        r#""parentBranch":"develop""#,
        r#""mergeStrategy":"merge""#,
        r#""currentStep":"merge""#,
    ] {
        assert!(state.contains(field), "update state lacks {field}: {state}");
    }
}

// Base update state uses the base branch key as its identity so `update
// --continue` can resume without a topic type or explicit branch argument.
#[test]
fn saves_self_describing_base_update_state() {
    let directory = setup_base_update_conflict();

    let state =
        std::fs::read_to_string(merge_state_path(directory.path())).expect("read update state");
    for field in [
        r#""action":"update""#,
        r#""branchType":"develop""#,
        r#""fullBranchName":"develop""#,
        r#""parentBranch":"main""#,
        r#""currentStep":"merge""#,
    ] {
        assert!(state.contains(field), "update state lacks {field}: {state}");
    }
}

// When both recovery flags are supplied, abort wins so the in-progress merge
// is safely rolled back rather than attempting a commit with unresolved files.
#[test]
fn abort_takes_precedence_over_continue() {
    let directory = setup_topic_conflict("merge");
    git(directory.path(), &["checkout", "feature/x"]);
    begin_topic_update_conflict(directory.path(), &["feature", "update", "x"]);
    let feature_tip = branch_tip(directory.path(), "feature/x");

    let aborted = git_flow(
        directory.path(),
        &["feature", "update", "--continue", "--abort", "x"],
    );
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert!(!merge_in_progress(directory.path()));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "feature/x"), feature_tip);
}

// Invoking update again over its own unresolved operation must report the
// existing owner and preserve both the Git merge and saved state unchanged.
#[test]
fn refuses_to_restart_an_update_that_is_already_in_progress() {
    let directory = setup_topic_conflict("merge");
    git(directory.path(), &["checkout", "feature/x"]);
    begin_topic_update_conflict(directory.path(), &["feature", "update", "x"]);
    let state_path = merge_state_path(directory.path());
    let state_before = std::fs::read(&state_path).expect("read update state");

    let repeated = git_flow(directory.path(), &["feature", "update", "x"]);
    assert_eq!(repeated.status.code(), Some(3));
    assert!(output_text(&repeated).contains("update"));
    assert!(merge_in_progress(directory.path()));
    assert_eq!(
        std::fs::read(state_path).expect("read unchanged state"),
        state_before
    );
}
