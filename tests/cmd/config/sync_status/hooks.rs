use super::super::support::{
    clear_local_gitflow_config, committed_repository, git_output, run_git, run_git_flow,
};

// Hook paths from a shared file are executable inputs, so sync must omit them
// unless this checkout explicitly trusts shared hooks while still copying
// ordinary settings and warning which trust control is required.
#[test]
fn skips_untrusted_shared_hook_path_but_syncs_other_keys() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    for (key, value) in [
        ("gitflow.path.hooks", "/some/hooks"),
        ("gitflow.feature.start.fetch", "true"),
    ] {
        run_git(
            directory.path(),
            &["config", "--file", ".gitflow", key, value],
        );
    }

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    assert!(
        String::from_utf8_lossy(&sync.stderr).contains("gitflow.shared.trustHooks"),
        "expected trust warning, got: {}",
        String::from_utf8_lossy(&sync.stderr)
    );
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get", "gitflow.path.hooks"]
        )
        .status
        .success()
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.feature.start.fetch"]
            )
            .stdout
        )
        .trim(),
        "true"
    );
}

// A fresh clone has the shared file but no copied local settings. Sync remains
// usable when autoInit is enabled and an untrusted hook is present: safe values
// are copied and the executable path remains absent.
#[test]
fn syncs_fresh_shared_checkout_without_applying_untrusted_hook() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    clear_local_gitflow_config(directory.path());
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.autoInit", "true"],
    );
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
    assert!(String::from_utf8_lossy(&sync.stderr).contains("gitflow.shared.trustHooks"));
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
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get", "gitflow.path.hooks"]
        )
        .status
        .success()
    );
}

// Once a trusted hook has been copied, revoking trust makes it stale local
// state. A later sync removes that executable path while preserving other
// shared-managed settings.
#[test]
fn removes_previously_trusted_hook_after_trust_is_revoked() {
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
    let trusted_sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(trusted_sync.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.path.hooks"]
            )
            .stdout
        )
        .trim(),
        "/some/hooks"
    );
    run_git(
        directory.path(),
        &["config", "--local", "--unset", "gitflow.shared.trustHooks"],
    );

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    assert!(String::from_utf8_lossy(&sync.stderr).contains("gitflow.shared.trustHooks"));
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get", "gitflow.path.hooks"]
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
                    "gitflow.branch.feature.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "feature/"
    );
}
