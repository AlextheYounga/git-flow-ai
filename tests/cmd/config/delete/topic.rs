use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Deleting a topic type removes its configuration without touching branch refs;
// the same command rejects absent types and base definitions rather than
// applying topic-specific deletion to the wrong workflow object.
#[test]
fn deletes_topic_configuration_and_rejects_invalid_targets() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let added = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "experimental",
            "main",
            "--prefix=experimental/",
            "--tag=true",
        ],
    );
    assert!(added.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.experimental.type"
                ]
            )
            .stdout
        )
        .trim(),
        "topic"
    );

    let deleted = run_git_flow(
        directory.path(),
        &["config", "delete", "topic", "experimental"],
    );
    assert!(
        deleted.status.success(),
        "topic delete failed: {}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.experimental"
            ]
        )
        .status
        .success()
    );
    assert!(
        !git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/experimental"]
        )
        .status
        .success()
    );

    let missing = run_git_flow(
        directory.path(),
        &["config", "delete", "topic", "nonexistent"],
    );
    assert_eq!(missing.status.code(), Some(5));
    let wrong_type = run_git_flow(directory.path(), &["config", "delete", "topic", "main"]);
    assert_eq!(wrong_type.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&wrong_type.stderr).contains("unknown branch type: base"));
}
