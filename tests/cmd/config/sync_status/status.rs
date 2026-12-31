use super::super::support::{
    clear_local_gitflow_config, committed_repository, git_output, run_git, run_git_flow,
};

// An initialized shared checkout reports success when all shared-managed values
// agree. Consumers can use this exit status to distinguish drift from a healthy
// shared configuration.
#[test]
fn reports_in_sync_shared_configuration() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert!(status.status.success());
    assert!(String::from_utf8_lossy(&status.stdout).contains("in sync"));
}

// Status compares shared-managed values, reports their key names, and ignores
// local-only control and runtime metadata. A drift exit code lets automation
// fail clearly without treating checkout-specific state as a team mismatch.
#[test]
fn reports_shared_drift_but_ignores_local_only_keys() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "gitflow.branch.feature.prefix",
            "feat/",
        ],
    );
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.autoInit", "true"],
    );
    run_git(
        directory.path(),
        &[
            "config",
            "--local",
            "gitflow.branch.feature/foo.base",
            "develop",
        ],
    );

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert_eq!(status.status.code(), Some(6));
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(output.contains("gitflow.branch.feature.prefix"));
    assert!(!output.contains("autoInit"));
    assert!(!output.contains("feature/foo.base"));
}

// A shared-only key and a local-only managed key are both drift: one is missing
// locally and one is stale locally. Status must surface both instead of
// considering only values that exist in both stores.
#[test]
fn reports_missing_and_stale_managed_keys() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "gitflow.feature.start.fetch",
            "true",
        ],
    );
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.branch.oldtype.type", "topic"],
    );

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert_eq!(status.status.code(), Some(6));
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(output.contains("gitflow.feature.start.fetch"));
    assert!(output.contains("gitflow.branch.oldtype.type"));
}

// Multi-value order is meaningful in Git config. The status comparison must
// identify a reordered push-option list as drift even when both sides contain
// the same values.
#[test]
fn reports_reordered_multi_value_setting_as_drift() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    for value in ["a", "b"] {
        run_git(
            directory.path(),
            &[
                "config",
                "--file",
                ".gitflow",
                "--add",
                "gitflow.feature.publish.push-option",
                value,
            ],
        );
    }
    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--local",
            "--unset-all",
            "gitflow.feature.publish.push-option",
        ],
    );
    for value in ["b", "a"] {
        run_git(
            directory.path(),
            &[
                "config",
                "--local",
                "--add",
                "gitflow.feature.publish.push-option",
                value,
            ],
        );
    }

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert_eq!(status.status.code(), Some(6));
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(output.contains("gitflow.feature.publish.push-option"));
}

// A repository without a shared file reports a successful status without
// creating one, preserving the read-only behavior for local-only users.
#[test]
fn reports_no_shared_config_without_creating_file() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert!(status.status.success());
    assert!(String::from_utf8_lossy(&status.stdout).contains("No shared"));
    assert!(!directory.path().join(".gitflow").exists());
}

// A malformed .gitflow is a parse error, not an in-sync result or ordinary
// drift. The command must name the file and leave existing local configuration
// untouched because status is observational only.
#[test]
fn reports_malformed_shared_file_without_mutating_local_config() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    std::fs::write(
        directory.path().join(".gitflow"),
        "[gitflow\nbroken = = =\n",
    )
    .expect("write malformed shared config");

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert!(!status.status.success());
    assert_ne!(status.status.code(), Some(6));
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(
        output.contains(".gitflow"),
        "unexpected status error: {output}"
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
        "feature/"
    );
}

// An untrusted hook path is intentionally omitted from both the comparison and
// the local config. Status reports the security note while remaining in sync,
// avoiding a false drift signal for an explicitly skipped executable setting.
#[test]
fn does_not_report_skipped_untrusted_hook_as_drift() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "gitflow.path.hooks",
            "/some/hooks",
        ],
    );
    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert!(status.status.success());
    let output = String::from_utf8_lossy(&status.stdout);
    assert!(output.contains("in sync"));
    assert!(output.contains("gitflow.path.hooks"));
}

// Revoking trust after a hook was copied makes the local hook stale. Status
// compares the filtered shared set with the actual local set and reports that
// leftover executable path as drift.
#[test]
fn reports_stale_local_hook_after_trust_is_revoked() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "gitflow.path.hooks",
            "/some/hooks",
        ],
    );
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.trustHooks", "true"],
    );
    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    run_git(
        directory.path(),
        &["config", "--local", "--unset", "gitflow.shared.trustHooks"],
    );

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert_eq!(status.status.code(), Some(6));
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(output.contains("gitflow.path.hooks"));
}

// Status on a fresh shared checkout must not auto-activate config, even when
// autoInit is enabled. It reports drift for the missing local managed keys and
// leaves the local config untouched.
#[test]
fn fresh_shared_checkout_status_is_read_only() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    clear_local_gitflow_config(directory.path());
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.autoInit", "true"],
    );

    let status = run_git_flow(directory.path(), &["config", "status"]);
    assert_eq!(status.status.code(), Some(6));
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get-regexp", "^gitflow\\.branch\\."]
        )
        .status
        .success()
    );
    assert!(!String::from_utf8_lossy(&status.stdout).contains("auto-initialized"));
}
