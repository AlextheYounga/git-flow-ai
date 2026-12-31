use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Shared rename updates .gitflow and re-syncs its managed settings locally.
// Shared-control keys survive, while a local-only shared-managed key is removed
// and never copied into the team file.
#[test]
fn renames_shared_topic_and_preserves_or_removes_local_settings_by_scope() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.autoInit", "true"],
    );
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.feature.start.fetch", "true"],
    );

    let renamed = run_git_flow(
        directory.path(),
        &["config", "rename", "topic", "feature", "feat", "--shared"],
    );
    assert!(
        renamed.status.success(),
        "shared topic rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    for args in [
        vec![
            "config",
            "--file",
            ".gitflow",
            "--get-regexp",
            "^gitflow\\.branch\\.feat\\.",
        ],
        vec![
            "config",
            "--local",
            "--get-regexp",
            "^gitflow\\.branch\\.feat\\.",
        ],
    ] {
        assert!(
            git_output(directory.path(), &args).status.success(),
            "expected renamed feat settings for {args:?}"
        );
    }
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--file",
                ".gitflow",
                "--get-regexp",
                "^gitflow\\.branch\\.feature\\."
            ]
        )
        .status
        .success()
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.feature\\."
            ]
        )
        .status
        .success()
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.shared.autoInit"]
            )
            .stdout
        )
        .trim(),
        "true"
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--file",
                ".gitflow",
                "--get",
                "gitflow.shared.autoInit"
            ]
        )
        .status
        .success()
    );
    for args in [
        vec!["config", "--local", "--get", "gitflow.feature.start.fetch"],
        vec![
            "config",
            "--file",
            ".gitflow",
            "--get",
            "gitflow.feature.start.fetch",
        ],
    ] {
        assert!(!git_output(directory.path(), &args).status.success());
    }
}
