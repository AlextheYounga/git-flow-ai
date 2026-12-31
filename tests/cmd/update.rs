use super::{
    support::{branch_exists, git, git_flow, git_flow_with_input, initialize, repository},
    update_support::{assert_success, branch_tip, commit_file, output_text, start_topic},
};

// A named branch can be updated while another branch is checked out; the
// command checks out the target and brings in its configured parent's commit.
#[test]
fn updates_a_named_topic_branch_from_its_parent() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "named");
    commit_file(
        directory.path(),
        "develop",
        "parent.txt",
        "from develop\n",
        "parent update",
    );

    let updated = git_flow(directory.path(), &["update", "feature/named"]);
    assert_success(&updated, "update");
    assert!(branch_exists(directory.path(), "feature/named"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/named"
    );
    git(directory.path(), &["checkout", "feature/named"]);
    assert!(directory.path().join("parent.txt").is_file());
}

// Conflicting parent and topic edits must stop the update with Git's conflict
// still available for the user to resolve instead of reporting success.
#[test]
fn reports_a_merge_conflict_during_update() {
    let directory = repository();
    initialize(directory.path());
    super::support::allow_unsafe_merge(directory.path());
    start_topic(directory.path(), "feature", "conflict");
    commit_file(
        directory.path(),
        "feature/conflict",
        "conflict.txt",
        "topic edit\n",
        "topic edit",
    );
    commit_file(
        directory.path(),
        "develop",
        "conflict.txt",
        "parent edit\n",
        "parent edit",
    );
    git(directory.path(), &["checkout", "feature/conflict"]);

    let updated = git_flow(directory.path(), &["feature", "update", "conflict"]);
    assert_eq!(updated.status.code(), Some(3));
    assert!(output_text(&updated).contains("unresolved conflicts"));
}

// A missing target is a branch-not-found failure and must not create a ref
// merely because its name resembles a configured topic branch.
#[test]
fn rejects_a_nonexistent_branch() {
    let directory = repository();
    initialize(directory.path());

    for arguments in [
        &["update", "feature/non-existent"][..],
        &["rebase", "non-existent-branch"][..],
    ] {
        let updated = git_flow(directory.path(), arguments);
        assert_eq!(updated.status.code(), Some(5));
        assert!(
            output_text(&updated).contains("does not exist"),
            "unexpected branch error: {}",
            output_text(&updated)
        );
    }
    assert!(!branch_exists(directory.path(), "feature/non-existent"));
}

// Without an explicit name, update applies to the checked-out topic and uses
// that type's configured parent to decide which commits to integrate.
#[test]
fn updates_the_current_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "current");
    commit_file(
        directory.path(),
        "develop",
        "parent.txt",
        "parent update\n",
        "parent update",
    );
    git(directory.path(), &["checkout", "feature/current"]);

    let updated = git_flow(directory.path(), &["feature", "update"]);
    assert_success(&updated, "update");
    assert!(directory.path().join("parent.txt").is_file());
}

// The top-level alias must infer a topic's parent from the checked-out branch
// and integrate parent commits without requiring the type-specific command.
#[test]
fn update_shorthand_updates_the_current_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "shorthand-update");
    commit_file(
        directory.path(),
        "develop",
        "shorthand-parent.txt",
        "parent update\n",
        "parent update",
    );
    git(directory.path(), &["checkout", "feature/shorthand-update"]);

    let updated = git_flow(directory.path(), &["update"]);

    assert_success(&updated, "update shorthand");
    assert!(output_text(&updated).contains("Successfully updated branch"));
    assert!(directory.path().join("shorthand-parent.txt").is_file());
}

// Overlapping configured prefixes cannot identify a unique parent strategy;
// declining the explicit-command prompt prevents shorthand update from
// choosing a topic type based on map iteration order.
#[test]
fn update_shorthand_stops_on_ambiguous_topic_prefix() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.prefix", "feat/"],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.hotfix.prefix", "feat/"],
    );
    git(directory.path(), &["checkout", "-b", "feat/ambiguous"]);

    let updated = git_flow_with_input(directory.path(), &["update"], "n\n");
    let output = output_text(&updated);

    assert!(!updated.status.success());
    assert!(output.contains("Ambiguous branch"), "{output}");
    assert!(output.contains("operation cancelled"), "{output}");
}

// Rebase shares the same topic inference as update, so an ambiguous prefix
// must be rejected before any base branch or strategy is selected.
#[test]
fn rebase_shorthand_stops_on_ambiguous_topic_prefix() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.prefix", "feat/"],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.hotfix.prefix", "feat/"],
    );
    git(directory.path(), &["checkout", "-b", "feat/ambiguous"]);

    let updated = git_flow_with_input(directory.path(), &["rebase"], "n\n");
    let output = output_text(&updated);

    assert!(!updated.status.success());
    assert!(output.contains("Ambiguous branch"), "{output}");
    assert!(output.contains("operation cancelled"), "{output}");
}

// Updating a base branch uses its configured parent and leaves the user on the
// selected base branch after the merge.
#[test]
fn updates_a_base_branch_from_its_parent() {
    let directory = repository();
    initialize(directory.path());
    commit_file(
        directory.path(),
        "main",
        "main-change.txt",
        "main change\n",
        "main change",
    );
    git(directory.path(), &["checkout", "develop"]);

    let updated = git_flow(directory.path(), &["update", "develop"]);
    assert_success(&updated, "base update");
    assert!(directory.path().join("main-change.txt").is_file());
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "develop"
    );
}

// `--rebase` overrides the configured strategy; the topic commit is replayed
// directly on the updated parent rather than preserved behind a merge commit.
#[test]
fn rebase_flag_updates_a_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "rebase");
    commit_file(
        directory.path(),
        "develop",
        "parent.txt",
        "parent update\n",
        "parent update",
    );
    commit_file(
        directory.path(),
        "feature/rebase",
        "topic.txt",
        "topic work\n",
        "topic work",
    );

    let updated = git_flow(directory.path(), &["update", "--rebase", "feature/rebase"]);
    assert_success(&updated, "rebase update");
    assert_eq!(
        branch_tip(directory.path(), "feature/rebase^"),
        branch_tip(directory.path(), "develop")
    );
}

// A CLI rebase override wins even when the topic type explicitly configures
// merge, preserving the command's advertised strategy override.
#[test]
fn rebase_flag_overrides_merge_configuration() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &[
            "config",
            "gitflow.branch.feature.downstreamStrategy",
            "merge",
        ],
    );
    start_topic(directory.path(), "feature", "override");
    commit_file(
        directory.path(),
        "develop",
        "parent.txt",
        "parent update\n",
        "parent update",
    );
    commit_file(
        directory.path(),
        "feature/override",
        "topic.txt",
        "topic work\n",
        "topic work",
    );

    let updated = git_flow(
        directory.path(),
        &["update", "--rebase", "feature/override"],
    );
    assert_success(&updated, "rebase update");
    assert_eq!(
        branch_tip(directory.path(), "feature/override^"),
        branch_tip(directory.path(), "develop")
    );
}

// Both rebase shorthands update the current topic without requiring a branch
// argument, and share the same history behavior as named `update --rebase`.
#[test]
fn rebase_forms_update_the_current_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "current-rebase");
    commit_file(
        directory.path(),
        "develop",
        "parent.txt",
        "parent update\n",
        "parent update",
    );
    commit_file(
        directory.path(),
        "feature/current-rebase",
        "topic.txt",
        "topic work\n",
        "topic work",
    );

    let updated = git_flow(directory.path(), &["update", "--rebase"]);
    assert_success(&updated, "update --rebase");
    assert!(directory.path().join("parent.txt").is_file());
    assert!(directory.path().join("topic.txt").is_file());

    let rebased = git_flow(directory.path(), &["rebase"]);
    assert_success(&rebased, "rebase");
}

// Release branches rebase from their configured parent when requested, so
// their independent commit remains on top of the parent's new commit.
#[test]
fn rebase_flag_updates_a_release_branch() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "release", "1.0.0");
    commit_file(
        directory.path(),
        "main",
        "parent.txt",
        "main update\n",
        "main update",
    );
    commit_file(
        directory.path(),
        "release/1.0.0",
        "release.txt",
        "release work\n",
        "release work",
    );

    let updated = git_flow(directory.path(), &["update", "--rebase", "release/1.0.0"]);
    assert_success(&updated, "release rebase");
    assert!(directory.path().join("parent.txt").is_file());
    assert!(directory.path().join("release.txt").is_file());
}

// Hotfix updates use the hotfix type's own parent rather than develop, ensuring
// the maintenance history follows its configured production line.
#[test]
fn rebase_flag_updates_a_hotfix_branch() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "hotfix", "urgent");
    commit_file(
        directory.path(),
        "main",
        "parent.txt",
        "main update\n",
        "main update",
    );
    commit_file(
        directory.path(),
        "hotfix/urgent",
        "hotfix.txt",
        "hotfix work\n",
        "hotfix work",
    );

    let updated = git_flow(directory.path(), &["update", "--rebase", "hotfix/urgent"]);
    assert_success(&updated, "hotfix rebase");
    assert!(directory.path().join("parent.txt").is_file());
    assert!(directory.path().join("hotfix.txt").is_file());
}

// An existing branch outside the configured base and topic families has no
// workflow parent and must be rejected instead of silently merging another ref.
#[test]
fn rejects_an_unconfigured_existing_branch() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "unconfigured"]);

    let updated = git_flow(directory.path(), &["update", "--rebase", "unconfigured"]);
    assert_eq!(updated.status.code(), Some(2));
    assert!(output_text(&updated).contains("unknown branch type"));
}

// A base branch can be rebased from its configured parent without changing
// either side's content; this is the base-branch form of `update --rebase`.
#[test]
fn rebase_flag_updates_a_base_branch() {
    let directory = repository();
    initialize(directory.path());
    commit_file(
        directory.path(),
        "main",
        "main-change.txt",
        "main change\n",
        "main change",
    );
    commit_file(
        directory.path(),
        "develop",
        "develop-change.txt",
        "develop change\n",
        "develop change",
    );

    let updated = git_flow(directory.path(), &["update", "--rebase", "develop"]);
    assert_success(&updated, "base rebase");
    assert!(directory.path().join("main-change.txt").is_file());
    assert!(directory.path().join("develop-change.txt").is_file());
    let rebased = git_flow(directory.path(), &["rebase"]);
    assert_success(&rebased, "base rebase");
}

// Update follows the currently configured parent, not the start-point value
// recorded when a topic branch was created; this keeps changes aligned after
// workflow policy is reconfigured.
#[test]
fn uses_configured_parent_instead_of_the_recorded_start_point() {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "parent-change");
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.parent", "main"],
    );
    commit_file(
        directory.path(),
        "develop",
        "develop-change.txt",
        "develop content\n",
        "develop change",
    );
    commit_file(
        directory.path(),
        "main",
        "main-change.txt",
        "main content\n",
        "main change",
    );

    let updated = git_flow(directory.path(), &["update", "feature/parent-change"]);
    assert_success(&updated, "update");
    git(directory.path(), &["checkout", "feature/parent-change"]);
    assert!(directory.path().join("main-change.txt").is_file());
    assert!(!directory.path().join("develop-change.txt").exists());
}
