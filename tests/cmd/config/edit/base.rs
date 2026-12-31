use super::super::support::{committed_repository, run_git, run_git_flow};

// Editing a base branch updates supplied settings, preserves omitted booleans,
// and honors both explicit boolean values. Those distinctions matter because a
// false flag must not be confused with an absent flag during a later edit.
#[test]
fn edits_base_strategies_and_auto_update_without_losing_omitted_values() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let strategy = run_git_flow(
        directory.path(),
        &[
            "config",
            "edit",
            "base",
            "develop",
            "--upstream-strategy=merge",
        ],
    );
    assert!(
        strategy.status.success(),
        "base strategy edit failed: {}",
        String::from_utf8_lossy(&strategy.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.develop.upstreamStrategy"
                ]
            )
            .stdout
        )
        .trim(),
        "merge"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.develop.autoUpdate"
                ]
            )
            .stdout
        )
        .trim(),
        "true"
    );

    let disabled = run_git_flow(
        directory.path(),
        &["config", "edit", "base", "develop", "--auto-update=false"],
    );
    assert!(disabled.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.develop.autoUpdate"
                ]
            )
            .stdout
        )
        .trim(),
        "false"
    );

    let added = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "base",
            "staging",
            "main",
            "--auto-update=false",
        ],
    );
    assert!(added.status.success());
    let enabled = run_git_flow(
        directory.path(),
        &["config", "edit", "base", "staging", "--auto-update=true"],
    );
    assert!(enabled.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.staging.autoUpdate"
                ]
            )
            .stdout
        )
        .trim(),
        "true"
    );
}

// An attempted base edit must resolve an existing configuration entry rather
// than create one, and its error exit code distinguishes a missing definition
// from an invalid strategy supplied for a valid branch.
