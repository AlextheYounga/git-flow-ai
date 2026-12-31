use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// A base type cannot be deleted while another definition depends on it, but
// deleting an unused base removes only its workflow configuration. Keeping the
// Git ref avoids data loss when a user removes a branch from the workflow graph.
#[test]
fn protects_dependent_base_and_keeps_deleted_branch_ref() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let staging = run_git_flow(
        directory.path(),
        &["config", "add", "base", "staging", "main"],
    );
    assert!(staging.status.success());

    let protected = run_git_flow(directory.path(), &["config", "delete", "base", "main"]);
    assert_eq!(protected.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&protected.stderr).contains("depends on it"));
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.branch.main.type"]
            )
            .stdout
        )
        .trim(),
        "base"
    );

    let deleted = run_git_flow(directory.path(), &["config", "delete", "base", "staging"]);
    assert!(
        deleted.status.success(),
        "base delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(String::from_utf8_lossy(&deleted.stdout).contains("Git branch was not deleted"));
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.staging\\."
            ]
        )
        .status
        .success()
    );
    assert!(
        git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/staging"]
        )
        .status
        .success()
    );

    let missing = run_git_flow(
        directory.path(),
        &["config", "delete", "base", "nonexistent"],
    );
    assert_eq!(missing.status.code(), Some(5));
}
