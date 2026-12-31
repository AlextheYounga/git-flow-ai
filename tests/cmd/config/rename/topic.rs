use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Topic rename carries every setting to the new identity without creating Git
// refs. Case-insensitive source lookup should remove the original subsection
// rather than leaving a duplicate under the caller's spelling.
#[test]
fn resolves_topic_source_canonically_and_preserves_settings() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let added = run_git_flow(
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
    assert!(added.status.success());

    let renamed = run_git_flow(
        directory.path(),
        &["config", "rename", "topic", "qa_feature", "QA_Regression"],
    );
    assert!(
        renamed.status.success(),
        "case-insensitive topic rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    for name in ["QA_Feature", "qa_feature"] {
        let pattern = format!("^gitflow\\.branch\\.{name}\\.");
        assert!(
            !git_output(
                directory.path(),
                &["config", "--local", "--get-regexp", &pattern]
            )
            .status
            .success(),
            "unexpected old topic section remains: {name}"
        );
    }
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.QA_Regression.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "qa/"
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "show-ref",
                "--verify",
                "--quiet",
                "refs/heads/QA_Regression"
            ]
        )
        .status
        .success()
    );
}
