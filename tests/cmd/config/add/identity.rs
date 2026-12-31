use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Branch identities are case-insensitive for lookup but retain the stored
// spelling. Adding a dependent through a differently cased parent must use the
// canonical ref on disk, which matters on case-sensitive filesystems.
#[test]
fn resolves_parent_names_case_insensitively_to_canonical_case() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let first = run_git_flow(directory.path(), &["config", "add", "base", "V9_Release"]);
    assert!(
        first.status.success(),
        "uppercase base add failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    for (name, parent) in [
        ("V10_Release", "V9_Release"),
        ("V11_Release", "v9_release"),
        ("V12_Release", "v9_RELEASE"),
    ] {
        let added = run_git_flow(directory.path(), &["config", "add", "base", name, parent]);
        assert!(
            added.status.success(),
            "parent lookup for {parent} failed: {}",
            String::from_utf8_lossy(&added.stderr)
        );
        let key = format!("gitflow.branch.{name}.parent");
        assert_eq!(
            String::from_utf8_lossy(
                &run_git(directory.path(), &["config", "--local", "--get", &key]).stdout
            )
            .trim(),
            "V9_Release"
        );
        assert!(
            git_output(
                directory.path(),
                &[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{name}")
                ]
            )
            .status
            .success()
        );
    }

    let candidate = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "candidate",
            "develop",
            "--starting-point=v9_release",
        ],
    );
    assert!(
        candidate.status.success(),
        "topic starting point lookup failed: {}",
        String::from_utf8_lossy(&candidate.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.candidate.startPoint"
                ]
            )
            .stdout
        )
        .trim(),
        "V9_Release"
    );

    let hotpatch = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "hotpatch",
            "v9_release",
            "--prefix=hp/",
        ],
    );
    assert!(
        hotpatch.status.success(),
        "topic parent lookup failed: {}",
        String::from_utf8_lossy(&hotpatch.stderr)
    );
    for key in ["parent", "startPoint"] {
        let key = format!("gitflow.branch.hotpatch.{key}");
        assert_eq!(
            String::from_utf8_lossy(
                &run_git(directory.path(), &["config", "--local", "--get", &key]).stdout
            )
            .trim(),
            "V9_Release"
        );
    }

    let base_duplicate = run_git_flow(
        directory.path(),
        &["config", "add", "base", "v9_release", "main"],
    );
    assert_eq!(base_duplicate.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&base_duplicate.stderr).contains("V9_Release"));
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get",
                "gitflow.branch.V9_Release.parent"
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
    let topic_duplicate = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "qa_feature",
            "develop",
            "--prefix=qa2/",
        ],
    );
    assert_eq!(topic_duplicate.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&topic_duplicate.stderr).contains("QA_Feature"));
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get",
                "gitflow.branch.qa_feature.type"
            ]
        )
        .status
        .success()
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.QA_Feature.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "qa/"
    );
}
