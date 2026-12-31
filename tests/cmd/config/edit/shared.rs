use super::super::support::{
    clear_local_gitflow_config, committed_repository, git_output, run_git, run_git_flow,
};

// A shared edit changes the committed .gitflow value and re-syncs local config,
// so the team file and the current checkout immediately agree on the new prefix.
#[test]
fn shared_topic_edit_updates_file_and_local_config() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());

    let edited = run_git_flow(
        directory.path(),
        &[
            "config",
            "edit",
            "topic",
            "feature",
            "--shared",
            "--prefix=feat/",
        ],
    );
    assert!(
        edited.status.success(),
        "shared topic edit failed: {}",
        String::from_utf8_lossy(&edited.stderr)
    );
    for args in [
        vec![
            "config",
            "--file",
            ".gitflow",
            "--get",
            "gitflow.branch.feature.prefix",
        ],
        vec![
            "config",
            "--local",
            "--get",
            "gitflow.branch.feature.prefix",
        ],
    ] {
        assert_eq!(
            String::from_utf8_lossy(&run_git(directory.path(), &args).stdout).trim(),
            "feat/"
        );
    }
}

// A checkout with only committed shared settings can edit .gitflow without
// requiring local initialization. This keeps shared-config changes available
// to a fresh clone before its local config has been activated.
#[test]
fn shared_topic_edit_works_without_local_initialization() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    clear_local_gitflow_config(directory.path());
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.autoInit", "true"],
    );
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get", "gitflow.version"]
        )
        .status
        .success()
    );

    let edited = run_git_flow(
        directory.path(),
        &[
            "config",
            "edit",
            "topic",
            "feature",
            "--shared",
            "--prefix=feat/",
        ],
    );
    assert!(
        edited.status.success(),
        "shared edit without local initialization failed: {}",
        String::from_utf8_lossy(&edited.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--file",
                    ".gitflow",
                    "--get",
                    "gitflow.branch.feature.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "feat/"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.feature.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "feat/"
    );
}

// Without --shared, an edit remains local: it must not rewrite the committed
// team file, and status must report the resulting managed-key drift.
#[test]
fn local_topic_edit_does_not_change_shared_file() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());

    let edited = run_git_flow(
        directory.path(),
        &["config", "edit", "topic", "feature", "--prefix=feat/"],
    );
    assert!(edited.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--file",
                    ".gitflow",
                    "--get",
                    "gitflow.branch.feature.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "feature/"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.feature.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "feat/"
    );
    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert_eq!(status.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&status.stdout).contains("gitflow.branch.feature.prefix"));
}
