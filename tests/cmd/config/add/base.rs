use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Adding a base branch changes both the durable workflow graph and Git refs.
// A configured parent supplies the new ref's start point, while duplicates and
// missing parents must fail without creating a second or orphaned definition.
#[test]
fn adds_base_branch_from_parent_and_rejects_invalid_additions() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let added = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "base",
            "staging",
            "main",
            "--upstream-strategy=merge",
            "--downstream-strategy=merge",
        ],
    );
    assert!(
        added.status.success(),
        "config add base failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.branch.staging.type"]
            )
            .stdout
        )
        .trim(),
        "base"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.staging.parent"
                ]
            )
            .stdout
        )
        .trim(),
        "main"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.staging.upstreamstrategy",
                ]
            )
            .stdout
        )
        .trim(),
        "merge"
    );
    assert!(
        run_git(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/staging"]
        )
        .status
        .success()
    );

    let production = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "base",
            "production",
            "--upstream-strategy=none",
            "--downstream-strategy=none",
        ],
    );
    assert!(
        production.status.success(),
        "root base add failed: {}",
        String::from_utf8_lossy(&production.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.production.upstreamstrategy"
                ]
            )
            .stdout
        )
        .trim(),
        "none"
    );
    assert!(
        git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/production"]
        )
        .status
        .success()
    );

    let circular = run_git_flow(
        directory.path(),
        &["config", "add", "base", "circular", "staging"],
    );
    assert!(
        circular.status.success(),
        "base with a non-circular dependency failed: {}",
        String::from_utf8_lossy(&circular.stderr)
    );

    let duplicate = run_git_flow(
        directory.path(),
        &["config", "add", "base", "staging", "main"],
    );
    assert_eq!(duplicate.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("already exists"));

    let missing_parent = run_git_flow(
        directory.path(),
        &["config", "add", "base", "orphan", "missing"],
    );
    assert_eq!(missing_parent.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&missing_parent.stderr).contains("missing"));
    let orphan = git_output(
        directory.path(),
        &["config", "--local", "--get", "gitflow.branch.orphan.type"],
    );
    assert!(!orphan.status.success());
}

// A configured parent without its Git ref makes branch creation fail. The
// command must roll back its persisted configuration so list never advertises
// a branch that was not actually created.
#[test]
fn failed_base_creation_rolls_back_configuration() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    run_git(directory.path(), &["checkout", "main"]);
    run_git(directory.path(), &["branch", "-D", "develop"]);

    let failed = run_git_flow(
        directory.path(),
        &["config", "add", "base", "qa", "develop"],
    );
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("create branch 'qa'"));
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.qa\\."
            ]
        )
        .status
        .success()
    );
    let listing = run_git_flow(directory.path(), &["config", "list"]);
    assert!(
        listing.status.success(),
        "config list failed after rollback: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    assert!(!String::from_utf8_lossy(&listing.stdout).contains("qa →"));
}

// Once the missing parent ref is restored, a failed base addition can be
// retried. Persisted configuration and the newly created Git ref must agree.
#[test]
fn can_retry_base_add_after_restoring_parent_ref() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    run_git(directory.path(), &["checkout", "main"]);
    run_git(directory.path(), &["branch", "-D", "develop"]);

    let failed = run_git_flow(
        directory.path(),
        &["config", "add", "base", "qa", "develop"],
    );
    assert!(!failed.status.success());
    run_git(directory.path(), &["branch", "develop", "main"]);

    let retry = run_git_flow(
        directory.path(),
        &["config", "add", "base", "qa", "develop"],
    );
    assert!(
        retry.status.success(),
        "retry after restoring parent failed: {}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.branch.qa.type"]
            )
            .stdout
        )
        .trim(),
        "base"
    );
    assert!(
        git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/qa"]
        )
        .status
        .success()
    );
}

// When the target ref already exists, adding a base definition adopts it
// rather than trying to recreate or move it; the configuration is still saved.
#[test]
fn base_add_adopts_an_existing_git_branch() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    run_git(directory.path(), &["branch", "qa", "main"]);

    let output = run_git_flow(directory.path(), &["config", "add", "base", "qa", "main"]);
    assert!(
        output.status.success(),
        "config add base failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Created branch 'qa'"));
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.branch.qa.type"]
            )
            .stdout
        )
        .trim(),
        "base"
    );
}
