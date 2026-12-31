use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Shared deletion removes the selected type from .gitflow and reconciles local
// config, while leaving other shared workflow definitions in both places.
#[test]
fn shared_topic_delete_removes_only_the_selected_definition() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    let added = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "qa", "develop", "--shared"],
    );
    assert!(added.status.success());

    let deleted = run_git_flow(
        directory.path(),
        &["config", "delete", "topic", "qa", "--shared"],
    );
    assert!(
        deleted.status.success(),
        "shared topic delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    for args in [
        vec![
            "config",
            "--file",
            ".gitflow",
            "--get-regexp",
            "^gitflow\\.branch\\.qa\\.",
        ],
        vec![
            "config",
            "--local",
            "--get-regexp",
            "^gitflow\\.branch\\.qa\\.",
        ],
    ] {
        assert!(!git_output(directory.path(), &args).status.success());
    }
    for args in [
        vec![
            "config",
            "--file",
            ".gitflow",
            "--get",
            "gitflow.branch.feature.type",
        ],
        vec!["config", "--local", "--get", "gitflow.branch.feature.type"],
    ] {
        assert_eq!(
            String::from_utf8_lossy(&run_git(directory.path(), &args).stdout).trim(),
            "topic"
        );
    }
}
