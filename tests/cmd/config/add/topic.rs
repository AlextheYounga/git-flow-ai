use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Topic types are configuration-only: they establish parent, starting point,
// prefix, strategy, and tagging policy without creating a Git branch. The
// defaults must remain derived from the type name and parent when omitted.
#[test]
fn adds_topic_type_with_explicit_and_default_settings() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let added = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "epic",
            "develop",
            "--prefix=epic/",
            "--starting-point=develop",
            "--upstream-strategy=squash",
            "--downstream-strategy=merge",
        ],
    );
    assert!(
        added.status.success(),
        "config add topic failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    for (key, expected) in [
        ("type", "topic"),
        ("parent", "develop"),
        ("startPoint", "develop"),
        ("prefix", "epic/"),
        ("upstreamStrategy", "squash"),
        ("downstreamStrategy", "merge"),
        ("tag", "false"),
    ] {
        let key = format!("gitflow.branch.epic.{key}");
        let actual = run_git(directory.path(), &["config", "--local", "--get", &key]);
        assert_eq!(
            String::from_utf8_lossy(&actual.stdout).trim(),
            expected,
            "{key}"
        );
    }
    assert!(
        !git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/epic"]
        )
        .status
        .success()
    );

    let explicit = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "experiment",
            "main",
            "--prefix=exp/",
            "--starting-point=main",
            "--upstream-strategy=merge",
            "--downstream-strategy=none",
            "--tag=true",
        ],
    );
    assert!(
        explicit.status.success(),
        "explicit topic add failed: {}",
        String::from_utf8_lossy(&explicit.stderr)
    );
    for (key, expected) in [
        ("parent", "main"),
        ("startPoint", "main"),
        ("prefix", "exp/"),
        ("upstreamStrategy", "merge"),
        ("downstreamStrategy", "none"),
        ("tag", "true"),
    ] {
        let key = format!("gitflow.branch.experiment.{key}");
        let actual = run_git(directory.path(), &["config", "--local", "--get", &key]);
        assert_eq!(
            String::from_utf8_lossy(&actual.stdout).trim(),
            expected,
            "{key}"
        );
    }

    let duplicate = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "feature", "develop"],
    );
    assert!(
        !duplicate.status.success(),
        "duplicate topic add unexpectedly succeeded"
    );
    assert_eq!(duplicate.status.code(), Some(4));

    let missing_parent = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "invalid-parent", "nonexistent"],
    );
    assert_eq!(missing_parent.status.code(), Some(5));

    let missing_starting_point = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "invalid-start",
            "develop",
            "--starting-point=nonexistent",
        ],
    );
    assert_eq!(missing_starting_point.status.code(), Some(5));
}
