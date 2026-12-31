use super::{
    integrate_support::{branch_tip, output_text, setup},
    support::{branch_exists, git, git_flow},
};

// Integration applies only to configured base branches; rejecting a topic ref
// before checkout or merge prevents a workflow command from acting on the wrong
// parent relationship.
#[test]
fn rejects_topic_branch_without_mutating_parent() {
    let directory = setup();
    let started = git_flow(directory.path(), &["feature", "start", "foo", "--no-fetch"]);
    assert!(
        started.status.success(),
        "start failed: {}",
        output_text(&started)
    );
    let parent_before = branch_tip(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "feature/foo"]);
    assert!(!integrated.status.success());
    let output = output_text(&integrated);
    assert!(output.contains("base branch"), "{output}");
    assert!(output.contains("finish"), "{output}");
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["tag", "--list"]).stdout)
            .trim()
            .is_empty()
    );
}

// A trunk has no integration target; the validation must run before any branch
// movement so a root base cannot be merged into an implicit destination.
#[test]
fn rejects_base_without_parent() {
    let directory = setup();
    let parent_before = branch_tip(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "main"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("parent"));
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
}

// A self-parent relationship is invalid and must be caught before Git starts a
// merge, which would otherwise report only a confusing already-up-to-date state.
#[test]
fn rejects_self_parent() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.branch.develop.parent", "develop"],
    );
    let before = branch_tip(directory.path(), "develop");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("itself"));
    assert_eq!(branch_tip(directory.path(), "develop"), before);
}

// `upstreamStrategy=none` explicitly disables integration; no parent mutation
// should occur even though both configured refs still exist.
#[test]
fn rejects_disabled_upstream_strategy() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.branch.develop.upstreamStrategy", "none"],
    );
    let before = branch_tip(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("strategy"));
    assert_eq!(branch_tip(directory.path(), "main"), before);
}

// An unknown branch name is reported as missing rather than being interpreted
// as a branch type or silently creating a target.
#[test]
fn rejects_unknown_branch() {
    let directory = setup();
    let integrated = git_flow(directory.path(), &["integrate", "nonexistent"]);
    assert_eq!(integrated.status.code(), Some(5));
}

// With no argument, the checked-out branch must be a configured base; current
// topic branches cannot be integrated as if they were base branches.
#[test]
fn rejects_current_topic_branch() {
    let directory = setup();
    let started = git_flow(directory.path(), &["feature", "start", "foo", "--no-fetch"]);
    assert!(
        started.status.success(),
        "start failed: {}",
        output_text(&started)
    );

    let integrated = git_flow(directory.path(), &["integrate"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("base branch"));
}

// A configured parent ref that was deleted is rejected before the integration
// starts, keeping the surviving source branch and its tip intact.
#[test]
fn rejects_missing_parent_ref() {
    let directory = setup();
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["branch", "-D", "main"]);
    let source_before = branch_tip(directory.path(), "develop");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert!(!integrated.status.success());
    assert_eq!(branch_tip(directory.path(), "develop"), source_before);
}

// A configured source ref may disappear independently of its configuration;
// the command must fail before saving resumable state or moving the parent.
#[test]
fn rejects_deleted_source_branch_without_saving_state() {
    let directory = setup();
    git(directory.path(), &["checkout", "main"]);
    git(directory.path(), &["branch", "-D", "develop"]);
    let parent_before = branch_tip(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("does not exist"));
    assert!(!super::integrate_support::merge_state_path(directory.path()).exists());
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
    assert!(branch_exists(directory.path(), "main"));
}

// Integration requires initialized git-flow configuration; a plain Git
// repository must remain untouched when the workflow command is unavailable.
#[test]
fn rejects_uninitialized_repository() {
    let directory = super::support::repository();
    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("not initialized"));
}
