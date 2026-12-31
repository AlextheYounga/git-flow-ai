use std::process::Command;

use super::{
    integrate_support::{branch_tip, merge_state_path, output_text, setup, setup_parent_conflict},
    support::{git, git_flow},
};

// Abort without an active operation is a forgiving no-op and must not change
// base refs or create continuation state.
#[test]
fn abort_without_operation_is_a_noop() {
    let directory = setup();
    let parent_before = branch_tip(directory.path(), "main");
    let source_before = branch_tip(directory.path(), "develop");

    let aborted = git_flow(directory.path(), &["integrate", "--abort"]);
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
    assert_eq!(branch_tip(directory.path(), "develop"), source_before);
    assert!(!merge_state_path(directory.path()).exists());
}

// Integrate refuses to take over a live finish conflict; preserving both its
// state record and Git's merge marker leaves recovery with the owning command.
#[test]
fn continue_refuses_foreign_finish_state() {
    let directory = begin_foreign_finish_conflict();
    let continued = git_flow(directory.path(), &["integrate", "--continue"]);
    assert!(!continued.status.success());
    assert!(output_text(&continued).contains("finish"));
    assert!(directory.path().join(".git/MERGE_HEAD").exists());
    let state = std::fs::read_to_string(merge_state_path(directory.path()))
        .expect("foreign finish state remains");
    assert!(state.contains("\"action\":\"finish\""));
}

// Abort must not clear or unwind a finish operation merely because both
// commands expose an `--abort` flag.
#[test]
fn abort_refuses_foreign_finish_state() {
    let directory = begin_foreign_finish_conflict();
    let aborted = git_flow(directory.path(), &["integrate", "--abort"]);
    assert!(!aborted.status.success());
    assert!(output_text(&aborted).contains("finish"));
    assert!(directory.path().join(".git/MERGE_HEAD").exists());
    let state = std::fs::read_to_string(merge_state_path(directory.path()))
        .expect("foreign finish state remains");
    assert!(state.contains("\"action\":\"finish\""));
}

// An update conflict is likewise owned by update; integrate's continue request
// must leave its rebase operation and persisted update state unchanged.
#[test]
fn continue_refuses_foreign_update_state() {
    let directory = setup();
    super::support::allow_unsafe_merge(directory.path());
    let started = git_flow(directory.path(), &["feature", "start", "foo", "--no-fetch"]);
    assert!(
        started.status.success(),
        "start failed: {}",
        output_text(&started)
    );
    super::integrate_support::commit_on(
        directory.path(),
        "feature/foo",
        "conflict.txt",
        "feature\n",
        "feature change",
    );
    super::integrate_support::commit_on(
        directory.path(),
        "develop",
        "conflict.txt",
        "develop\n",
        "develop change",
    );
    git(directory.path(), &["checkout", "feature/foo"]);
    let update = git_flow(directory.path(), &["feature", "update", "foo"]);
    assert_eq!(update.status.code(), Some(3), "{}", output_text(&update));

    let continued = git_flow(directory.path(), &["integrate", "--continue"]);
    assert!(!continued.status.success());
    assert!(output_text(&continued).contains("update"));
    assert!(directory.path().join(".git/rebase-merge").exists());
    let state = std::fs::read_to_string(merge_state_path(directory.path()))
        .expect("foreign update state remains");
    assert!(state.contains("\"action\":\"update\""));
}

fn begin_foreign_finish_conflict() -> tempfile::TempDir {
    let directory = setup_parent_conflict();
    git(directory.path(), &["checkout", "main"]);
    let conflict = Command::new("git")
        .args(["merge", "develop"])
        .current_dir(directory.path())
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env(
            "GIT_CONFIG_SYSTEM",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .expect("start foreign finish merge conflict");
    assert!(!conflict.status.success(), "expected a real merge conflict");
    std::fs::create_dir_all(
        merge_state_path(directory.path())
            .parent()
            .expect("merge-state parent"),
    )
    .expect("create merge-state directory");
    std::fs::write(
        merge_state_path(directory.path()),
        r#"{"action":"finish","branchType":"feature","branchName":"foo","currentStep":"merge","parentBranch":"develop","mergeStrategy":"merge","fullBranchName":"feature/foo"}"#,
    )
    .expect("write foreign finish state");
    directory
}
