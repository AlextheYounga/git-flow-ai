use super::{
    integrate_support::{
        assert_success, begin_conflicting_integrate, branch_tip, is_ancestor, merge_state_path,
        output_text, setup, setup_parent_conflict, tag_exists,
    },
    support::{git, git_flow},
};

// A merge conflict persists integration state until the staged resolution is
// committed through --continue; the original tag choice and child update survive.
#[test]
fn continues_parent_merge_conflict() {
    let directory = setup_parent_conflict();
    let conflicted =
        begin_conflicting_integrate(directory.path(), &["integrate", "develop", "--tag", "v2"]);
    assert!(output_text(&conflicted).contains("conflict"));
    assert!(directory.path().join(".git/MERGE_HEAD").is_file());
    assert!(merge_state_path(directory.path()).is_file());

    std::fs::write(
        directory.path().join("conflict.txt"),
        "resolved integration\n",
    )
    .expect("resolve parent merge conflict");
    git(directory.path(), &["add", "conflict.txt"]);
    let continued = git_flow(directory.path(), &["integrate", "--continue"]);
    assert_success(&continued, "continue parent merge");
    assert!(!directory.path().join(".git/MERGE_HEAD").exists());
    assert!(tag_exists(directory.path(), "v2"));
    assert!(is_ancestor(
        directory.path(),
        &branch_tip(directory.path(), "main"),
        "develop"
    ));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(current_branch(directory.path()), "main");
}

// Aborting a parent merge conflict restores the pre-integration refs and source
// checkout, and leaves no tag, operation marker, or continuation state behind.
#[test]
fn aborts_parent_merge_conflict() {
    let directory = setup_parent_conflict();
    let parent_before = branch_tip(directory.path(), "main");
    let source_before = branch_tip(directory.path(), "develop");
    begin_conflicting_integrate(directory.path(), &["integrate", "develop", "--tag", "v2"]);

    let aborted = git_flow(directory.path(), &["integrate", "--abort"]);
    assert_success(&aborted, "abort parent merge");
    assert!(!directory.path().join(".git/MERGE_HEAD").exists());
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
    assert_eq!(branch_tip(directory.path(), "develop"), source_before);
    assert!(!tag_exists(directory.path(), "v2"));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(current_branch(directory.path()), "develop");
}

// A rebase conflict resumes on the source branch, then fast-forwards the parent
// to rewritten history; resolution and tag creation happen once.
#[test]
fn continues_parent_rebase_conflict() {
    let directory = setup_parent_conflict();
    let original_source = branch_tip(directory.path(), "develop");
    let conflicted =
        begin_conflicting_integrate(directory.path(), &["integrate", "develop", "--rebase"]);
    assert!(output_text(&conflicted).contains("conflict"));
    assert!(directory.path().join(".git/rebase-merge").exists());
    assert!(merge_state_path(directory.path()).is_file());

    std::fs::write(directory.path().join("conflict.txt"), "resolved rebase\n")
        .expect("resolve rebase conflict");
    git(directory.path(), &["add", "conflict.txt"]);
    let continued = git_flow(directory.path(), &["integrate", "--continue"]);
    assert_success(&continued, "continue parent rebase");
    assert!(!directory.path().join(".git/rebase-merge").exists());
    assert_ne!(branch_tip(directory.path(), "develop"), original_source);
    assert!(is_ancestor(
        directory.path(),
        &branch_tip(directory.path(), "develop"),
        "main"
    ));
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(current_branch(directory.path()), "main");
}

// Aborting a source rebase restores its original tip and leaves the parent
// unchanged, so a failed integration cannot rewrite branch history.
#[test]
fn aborts_parent_rebase_conflict() {
    let directory = setup_parent_conflict();
    let parent_before = branch_tip(directory.path(), "main");
    let source_before = branch_tip(directory.path(), "develop");
    begin_conflicting_integrate(directory.path(), &["integrate", "develop", "--rebase"]);

    let aborted = git_flow(directory.path(), &["integrate", "--abort"]);
    assert_success(&aborted, "abort parent rebase");
    assert!(!directory.path().join(".git/rebase-merge").exists());
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
    assert_eq!(branch_tip(directory.path(), "develop"), source_before);
    assert!(!merge_state_path(directory.path()).exists());
    assert_eq!(current_branch(directory.path()), "develop");
}

// A child-update merge conflict resumes only that child step; the already
// completed parent merge and tag must not be repeated or moved.
#[test]
fn continues_child_merge_conflict_without_reintegrating_parent() {
    let directory = setup();
    create_child(directory.path(), "staging", "merge", "staging content\n");
    commit_on_develop_conflict(directory.path());
    begin_conflicting_integrate(directory.path(), &["integrate", "develop", "--tag", "v2"]);
    assert!(directory.path().join(".git/MERGE_HEAD").is_file());
    let main_at_conflict = branch_tip(directory.path(), "main");
    let tag_at_conflict = branch_tip(directory.path(), "v2");
    let merge_count_at_conflict = super::integrate_support::merge_count(directory.path(), "main");
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(merge_state_path(directory.path())).unwrap())
            .expect("parse integration state");
    assert_eq!(state["currentStep"], "update_children");
    assert_eq!(state["currentChildBranch"], "staging");

    std::fs::write(directory.path().join("conflict.txt"), "resolved child\n")
        .expect("resolve child merge conflict");
    git(directory.path(), &["add", "conflict.txt"]);
    let continued = git_flow(directory.path(), &["integrate", "--continue"]);
    assert_success(&continued, "continue child merge");
    assert_eq!(branch_tip(directory.path(), "main"), main_at_conflict);
    assert_eq!(branch_tip(directory.path(), "v2"), tag_at_conflict);
    assert_eq!(
        super::integrate_support::merge_count(directory.path(), "main"),
        merge_count_at_conflict
    );
    assert!(is_ancestor(directory.path(), &main_at_conflict, "staging"));
    assert!(!merge_state_path(directory.path()).exists());
}

// Child rebase abort must use the child's downstream strategy rather than the
// parent integration strategy, preserving completed parent/earlier-child work.
#[test]
fn aborts_child_rebase_conflict_with_parent_work_preserved() {
    let directory = setup();
    create_child(directory.path(), "early", "merge", "early\n");
    create_child(directory.path(), "staging", "rebase", "staging content\n");
    commit_on_develop_conflict(directory.path());
    let early_before = branch_tip(directory.path(), "early");
    let conflicted =
        begin_conflicting_integrate(directory.path(), &["integrate", "develop", "--tag", "v2"]);
    assert!(output_text(&conflicted).contains("conflict"));
    assert!(directory.path().join(".git/rebase-merge").exists());
    let main_at_conflict = branch_tip(directory.path(), "main");
    let tag_at_conflict = branch_tip(directory.path(), "v2");
    let early_at_conflict = branch_tip(directory.path(), "early");
    assert_ne!(early_at_conflict, early_before);
    assert!(is_ancestor(directory.path(), &main_at_conflict, "early"));

    let aborted = git_flow(directory.path(), &["integrate", "--abort"]);
    assert_success(&aborted, "abort child rebase");
    assert!(!directory.path().join(".git/rebase-merge").exists());
    assert_eq!(branch_tip(directory.path(), "main"), main_at_conflict);
    assert_eq!(branch_tip(directory.path(), "v2"), tag_at_conflict);
    assert_eq!(branch_tip(directory.path(), "early"), early_at_conflict);
    assert!(!merge_state_path(directory.path()).exists());
}

fn create_child(directory: &std::path::Path, name: &str, strategy: &str, contents: &str) {
    git(directory, &["checkout", "-b", name, "main"]);
    for (key, value) in [
        ("type", "base"),
        ("parent", "main"),
        ("autoUpdate", "true"),
        ("downstreamStrategy", strategy),
    ] {
        git(
            directory,
            &["config", &format!("gitflow.branch.{name}.{key}"), value],
        );
    }
    if name == "staging" {
        commit_on_staging_conflict(directory, contents);
    } else {
        super::integrate_support::commit_on(
            directory,
            name,
            "early.txt",
            contents,
            "child-only change",
        );
    }
}

fn commit_on_staging_conflict(directory: &std::path::Path, contents: &str) {
    super::integrate_support::commit_on(
        directory,
        "staging",
        "conflict.txt",
        contents,
        "staging conflict change",
    );
}

fn commit_on_develop_conflict(directory: &std::path::Path) {
    super::integrate_support::commit_on(
        directory,
        "develop",
        "conflict.txt",
        "develop content\n",
        "develop conflict change",
    );
}

fn current_branch(directory: &std::path::Path) -> String {
    String::from_utf8_lossy(&git(directory, &["branch", "--show-current"]).stdout)
        .trim()
        .to_owned()
}
