use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Renaming a configured base also renames its Git ref and updates child
// relationships. Missing sources and names already owned by another definition
// are rejected without replacing the existing branch configuration.
#[test]
fn renames_base_and_rejects_missing_or_colliding_names() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let renamed = run_git_flow(
        directory.path(),
        &["config", "rename", "base", "develop", "integration"],
    );
    assert!(
        renamed.status.success(),
        "base rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.integration.type"
                ]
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
                    "gitflow.branch.feature.parent"
                ]
            )
            .stdout
        )
        .trim(),
        "integration"
    );
    assert!(
        git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/integration"]
        )
        .status
        .success()
    );
    assert!(
        !git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/develop"]
        )
        .status
        .success()
    );

    let missing = run_git_flow(
        directory.path(),
        &["config", "rename", "base", "nonexistent", "newname"],
    );
    assert_eq!(missing.status.code(), Some(5));
    let collision = run_git_flow(
        directory.path(),
        &["config", "rename", "base", "integration", "main"],
    );
    assert_eq!(collision.status.code(), Some(4));
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.integration.type"
                ]
            )
            .stdout
        )
        .trim(),
        "base"
    );
}

// A case-insensitive source lookup must preserve the stored spelling for Git
// refs and dependent configuration; otherwise a rename can leave old-case
// sections or dangling branch relationships behind.
#[test]
fn resolves_base_source_canonically_and_updates_children() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let first = run_git_flow(directory.path(), &["config", "add", "base", "V9_Release"]);
    assert!(first.status.success());
    let child = run_git_flow(
        directory.path(),
        &["config", "add", "base", "V10_Release", "V9_Release"],
    );
    assert!(child.status.success());

    let renamed = run_git_flow(
        directory.path(),
        &["config", "rename", "base", "v9_release", "V9_Stable"],
    );
    assert!(
        renamed.status.success(),
        "case-insensitive base rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.V9_Release\\."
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
                    "gitflow.branch.V9_Stable.type"
                ]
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
                    "gitflow.branch.V10_Release.parent"
                ]
            )
            .stdout
        )
        .trim(),
        "V9_Stable"
    );
    for (branch, exists) in [("V9_Stable", true), ("V9_Release", false)] {
        assert_eq!(
            git_output(
                directory.path(),
                &[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{branch}")
                ]
            )
            .status
            .success(),
            exists,
            "unexpected ref state for {branch}"
        );
    }
}

// A case variant of a different configured branch is a collision, not a
// case-only self-rename. The rejection must leave both config entries and both
// refs intact so no branch can be displaced by case folding.
#[test]
fn rejects_base_rename_collision_without_changing_config_or_refs() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    for branch in ["V9_Release", "Preprod"] {
        let added = run_git_flow(directory.path(), &["config", "add", "base", branch]);
        assert!(added.status.success());
    }

    let collision = run_git_flow(
        directory.path(),
        &["config", "rename", "base", "Preprod", "v9_release"],
    );
    assert_eq!(collision.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&collision.stderr).contains("V9_Release"));
    for branch in ["V9_Release", "Preprod"] {
        assert_eq!(
            String::from_utf8_lossy(
                &run_git(
                    directory.path(),
                    &[
                        "config",
                        "--local",
                        "--get",
                        &format!("gitflow.branch.{branch}.type")
                    ]
                )
                .stdout
            )
            .trim(),
            "base"
        );
        assert!(
            git_output(
                directory.path(),
                &[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{branch}")
                ]
            )
            .status
            .success()
        );
    }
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
}

// A branch can be renamed to a different capitalization of its own identity.
// The stored section must move to that spelling and the corresponding Git ref
// must still exist under the requested name.
#[test]
fn allows_base_case_only_self_rename() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let added = run_git_flow(directory.path(), &["config", "add", "base", "V9_Release"]);
    assert!(added.status.success());

    let renamed = run_git_flow(
        directory.path(),
        &["config", "rename", "base", "V9_Release", "v9_release"],
    );
    assert!(
        renamed.status.success(),
        "case-only base rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert!(
        !git_output(
            directory.path(),
            &[
                "config",
                "--local",
                "--get-regexp",
                "^gitflow\\.branch\\.V9_Release\\."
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
                    "gitflow.branch.v9_release.type"
                ]
            )
            .stdout
        )
        .trim(),
        "base"
    );
    assert!(
        git_output(
            directory.path(),
            &["show-ref", "--verify", "--quiet", "refs/heads/v9_release"]
        )
        .status
        .success()
    );
}
