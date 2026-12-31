use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Sync imports a shared-only key so commands using that setting see the
// committed value locally. It must use the existing shared file, not invent one.
#[test]
fn copies_shared_only_values_to_local_config() {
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

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(
        sync.status.success(),
        "config sync failed: {}",
        String::from_utf8_lossy(&sync.stderr)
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

// Removing a definition from the source file makes its local section stale.
// Sync must delete every managed key for that type while retaining unrelated
// defaults, so removed workflow types cannot remain active in this checkout.
#[test]
fn removes_local_sections_absent_from_shared_config() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    let added = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "qa", "develop", "--shared"],
    );
    assert!(added.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "--remove-section",
            "gitflow.branch.qa",
        ],
    );

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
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

// Multi-valued Git settings are synchronized as ordered lists, not as one
// string. When the shared file drops a value, the old local list must be
// replaced so an obsolete push option is not still applied.
#[test]
fn removes_dropped_value_from_multi_value_setting() {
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
    let initial = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(initial.status.success());

    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "--unset-all",
            "gitflow.feature.publish.push-option",
        ],
    );
    run_git(
        directory.path(),
        &[
            "config",
            "--file",
            ".gitflow",
            "--add",
            "gitflow.feature.publish.push-option",
            "a",
        ],
    );
    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    let values = run_git(
        directory.path(),
        &[
            "config",
            "--local",
            "--get-all",
            "gitflow.feature.publish.push-option",
        ],
    );
    assert_eq!(
        String::from_utf8_lossy(&values.stdout)
            .lines()
            .collect::<Vec<_>>(),
        ["a"]
    );
}

// Shared settings are authoritative even when local values differ. A sync
// repairs the checkout to the committed setting instead of merging both values.
#[test]
fn overwrites_local_value_with_shared_value() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &[
            "config",
            "--local",
            "gitflow.branch.feature.prefix",
            "local/",
        ],
    );

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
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

// Sync touches only shared-managed keys. Shared-control settings and runtime
// branch metadata describe this checkout and must survive synchronization.
#[test]
fn preserves_local_only_control_and_runtime_keys() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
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

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    for (key, expected) in [
        ("gitflow.shared.autoInit", "true"),
        ("gitflow.branch.feature/foo.base", "develop"),
    ] {
        assert_eq!(
            String::from_utf8_lossy(
                &run_git(directory.path(), &["config", "--local", "--get", key]).stdout
            )
            .trim(),
            expected,
            "{key}"
        );
    }
}

// Without .gitflow, sync is a successful no-op and must not create the shared
// file. This allows repositories using only local git-flow config to run the
// command safely.
#[test]
fn reports_no_shared_file_without_creating_one() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(sync.status.success());
    assert!(
        String::from_utf8_lossy(&sync.stdout).contains("No shared"),
        "unexpected sync output: {}",
        String::from_utf8_lossy(&sync.stdout)
    );
    assert!(!directory.path().join(".gitflow").exists());
}

// A malformed shared file must be rejected before local settings are touched;
// otherwise a partial copy could leave workflow config in a misleading state.
#[test]
fn rejects_malformed_shared_file_without_partial_sync() {
    let directory = committed_repository();
    std::fs::write(
        directory.path().join(".gitflow"),
        "[gitflow\nbroken = = =\n",
    )
    .expect("write malformed shared config");

    let sync = run_git_flow(directory.path(), &["config", "sync"]);
    assert!(!sync.status.success());
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&sync.stdout),
        String::from_utf8_lossy(&sync.stderr)
    );
    assert!(output.contains(".gitflow"), "unexpected error: {output}");
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get-regexp", "^gitflow\\.branch\\."]
        )
        .status
        .success()
    );
}
