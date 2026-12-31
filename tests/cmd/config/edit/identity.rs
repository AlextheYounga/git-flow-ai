use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Case-variant edit requests resolve to their persisted canonical identities.
// The same behavior applies to both command families and topic starting points,
// preventing an edit from creating a second Git-config subsection under a
// different spelling.
#[test]
fn edits_base_and_topic_definitions_using_canonical_names() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let base = run_git_flow(directory.path(), &["config", "add", "base", "V9_Release"]);
    assert!(base.status.success());

    let base_edit = run_git_flow(
        directory.path(),
        &[
            "config",
            "edit",
            "base",
            "v9_release",
            "--upstream-strategy=rebase",
        ],
    );
    assert!(
        base_edit.status.success(),
        "case-insensitive base edit failed: {}",
        String::from_utf8_lossy(&base_edit.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.V9_Release.upstreamStrategy"
                ]
            )
            .stdout
        )
        .trim(),
        "rebase"
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.v9_release\\."
            ]
        )
        .status
        .success()
    );

    let topic = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "QA_Feature",
            "develop",
            "--prefix=qa/",
        ],
    );
    assert!(topic.status.success());
    let topic_edit = run_git_flow(
        directory.path(),
        &[
            "config",
            "edit",
            "topic",
            "qa_feature",
            "--upstream-strategy=rebase",
        ],
    );
    assert!(
        topic_edit.status.success(),
        "case-insensitive topic edit failed: {}",
        String::from_utf8_lossy(&topic_edit.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.QA_Feature.upstreamStrategy"
                ]
            )
            .stdout
        )
        .trim(),
        "rebase"
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.qa_feature\\."
            ]
        )
        .status
        .success()
    );

    let starting_point = run_git_flow(
        directory.path(),
        &[
            "config",
            "edit",
            "topic",
            "QA_Feature",
            "--starting-point=v9_release",
        ],
    );
    assert!(starting_point.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.QA_Feature.startPoint"
                ]
            )
            .stdout
        )
        .trim(),
        "V9_Release"
    );
}
