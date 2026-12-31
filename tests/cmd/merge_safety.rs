use std::{
    path::Path,
    process::{Command, Output},
};

use super::{
    integrate_support::{
        branch_tip as integrate_branch_tip, output_text as integrate_output_text,
        setup_parent_conflict, tag_exists,
    },
    support::{branch_exists, git, git_flow, initialize, repository},
    update_support::{branch_tip, commit_file, output_text, start_topic},
};

fn conflicting_feature() -> tempfile::TempDir {
    let directory = repository();
    initialize(directory.path());
    start_topic(directory.path(), "feature", "conflict");
    commit_file(
        directory.path(),
        "feature/conflict",
        "conflict.txt",
        "feature version\n",
        "feature edit",
    );
    commit_file(
        directory.path(),
        "develop",
        "conflict.txt",
        "develop version\n",
        "develop edit",
    );
    directory
}

fn worktree_is_clean(directory: &Path) -> bool {
    String::from_utf8_lossy(&git(directory, &["status", "--porcelain"]).stdout)
        .trim()
        .is_empty()
}

fn merge_state_path(directory: &Path) -> std::path::PathBuf {
    directory
        .join(".git")
        .join("gitflow")
        .join("state")
        .join("merge.json")
}

fn git_flow_with_global_config(directory: &Path, global_config: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_git-flow"));
    command.args(args).current_dir(directory);
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG") {
            command.env_remove(key.as_ref());
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", global_config)
        .env(
            "GIT_CONFIG_SYSTEM",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .expect("run git-flow command with global config")
}

// A conflicting finish must be rejected before Git starts the merge: the user
// keeps a clean worktree, both branch tips, and no continuation state to
// recover, and the error names the setting that opts into the old behavior.
#[test]
fn finish_refuses_conflicting_merge_by_default() {
    let directory = conflicting_feature();
    let feature_tip = branch_tip(directory.path(), "feature/conflict");
    let parent_tip = branch_tip(directory.path(), "develop");

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "conflict", "--no-fetch", "--no-push"],
    );

    assert_eq!(
        finished.status.code(),
        Some(3),
        "{}",
        output_text(&finished)
    );
    let output = output_text(&finished);
    assert!(output.contains("would result in conflicts"), "{output}");
    assert!(output.contains("gitflow.merge.allowUnsafe"), "{output}");
    assert!(branch_exists(directory.path(), "feature/conflict"));
    assert_eq!(
        branch_tip(directory.path(), "feature/conflict"),
        feature_tip
    );
    assert_eq!(branch_tip(directory.path(), "develop"), parent_tip);
    assert!(worktree_is_clean(directory.path()));
    assert!(!directory.path().join(".git/MERGE_HEAD").exists());
    assert!(!merge_state_path(directory.path()).exists());
}

// The unsafe-merge setting is read from the global Git config, as a user
// would set it once for every repository. With it enabled, the merge conflicts
// as before and the retained --abort command restores a clean feature branch.
#[test]
fn global_config_allows_conflicting_finish_and_abort_recovers() {
    let directory = conflicting_feature();
    let feature_tip = branch_tip(directory.path(), "feature/conflict");
    let parent_tip = branch_tip(directory.path(), "develop");
    let global = tempfile::tempdir().expect("create global config directory");
    let global_config = global.path().join("gitconfig");
    git(
        directory.path(),
        &[
            "config",
            "--file",
            global_config.to_str().expect("UTF-8 global config path"),
            "gitflow.merge.allowUnsafe",
            "true",
        ],
    );

    let finished = git_flow_with_global_config(
        directory.path(),
        &global_config,
        &["feature", "finish", "conflict", "--no-fetch", "--no-push"],
    );
    assert_eq!(
        finished.status.code(),
        Some(3),
        "{}",
        output_text(&finished)
    );
    assert!(directory.path().join(".git/MERGE_HEAD").exists());
    assert!(merge_state_path(directory.path()).exists());

    let aborted = git_flow_with_global_config(
        directory.path(),
        &global_config,
        &["feature", "finish", "conflict", "--abort"],
    );
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        output_text(&aborted)
    );
    assert!(!directory.path().join(".git/MERGE_HEAD").exists());
    assert!(!merge_state_path(directory.path()).exists());
    assert!(branch_exists(directory.path(), "feature/conflict"));
    assert_eq!(
        branch_tip(directory.path(), "feature/conflict"),
        feature_tip
    );
    assert_eq!(branch_tip(directory.path(), "develop"), parent_tip);
    assert!(worktree_is_clean(directory.path()));
}

// Update uses the same safety boundary, including its default rebase strategy:
// a conflicting update must not leave a rebase in progress or rewrite either
// branch.
#[test]
fn update_refuses_conflicting_rebase_by_default() {
    let directory = conflicting_feature();
    let feature_tip = branch_tip(directory.path(), "feature/conflict");
    let parent_tip = branch_tip(directory.path(), "develop");
    git(directory.path(), &["checkout", "feature/conflict"]);

    let updated = git_flow(directory.path(), &["feature", "update", "conflict"]);

    assert_eq!(updated.status.code(), Some(3), "{}", output_text(&updated));
    assert!(output_text(&updated).contains("would result in conflicts"));
    assert_eq!(
        branch_tip(directory.path(), "feature/conflict"),
        feature_tip
    );
    assert_eq!(branch_tip(directory.path(), "develop"), parent_tip);
    assert!(worktree_is_clean(directory.path()));
    assert!(!directory.path().join(".git/rebase-merge").exists());
    assert!(!merge_state_path(directory.path()).exists());
}

// Integrate is a merge path too: a conflicting base-to-parent integration must
// fail before creating a merge, tag, or continuation state.
#[test]
fn integrate_refuses_conflicting_merge_by_default() {
    let directory = setup_parent_conflict();
    let parent_tip = integrate_branch_tip(directory.path(), "main");
    let source_tip = integrate_branch_tip(directory.path(), "develop");

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--tag", "v2"]);

    assert_eq!(
        integrated.status.code(),
        Some(3),
        "{}",
        integrate_output_text(&integrated)
    );
    assert!(integrate_output_text(&integrated).contains("would result in conflicts"));
    assert_eq!(integrate_branch_tip(directory.path(), "main"), parent_tip);
    assert_eq!(
        integrate_branch_tip(directory.path(), "develop"),
        source_tip
    );
    assert!(!tag_exists(directory.path(), "v2"));
    assert!(worktree_is_clean(directory.path()));
    assert!(!directory.path().join(".git/MERGE_HEAD").exists());
    assert!(!merge_state_path(directory.path()).exists());
}
