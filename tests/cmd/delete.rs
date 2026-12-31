use super::support::{
    branch_exists, config_value, git, git_flow, initialize, repository, repository_with_remote,
};

fn start_feature(directory: &std::path::Path, name: &str) {
    let start = git_flow(
        directory,
        &["feature", "start", name, "--no-fetch", "--no-note"],
    );
    assert!(
        start.status.success(),
        "feature start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
}

fn create_unmerged_commit(directory: &std::path::Path) {
    std::fs::write(directory.join("unmerged.txt"), "feature change").expect("write feature change");
    git(directory, &["add", "unmerged.txt"]);
    git(directory, &["commit", "-m", "Add unmerged feature change"]);
}

fn publish_feature(directory: &std::path::Path, name: &str) {
    let branch = format!("feature/{name}");
    git(directory, &["push", "-u", "origin", &branch]);
}

fn remote_branch_exists(directory: &std::path::Path, remote: &str, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    !git(directory, &["ls-remote", "--heads", remote, &reference])
        .stdout
        .is_empty()
}

// Git's mergedness rule protects unmerged work by default; an explicit force
// delete is the user-controlled escape hatch and still removes the local ref.
#[test]
fn refuses_unmerged_work_without_force_and_deletes_it_with_force() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "unmerged");
    create_unmerged_commit(directory.path());

    let refused = git_flow(directory.path(), &["feature", "delete", "unmerged"]);
    assert!(!refused.status.success());
    assert!(branch_exists(directory.path(), "feature/unmerged"));

    let deleted = git_flow(directory.path(), &["feature", "delete", "-f", "unmerged"]);
    assert!(deleted.status.success());
    assert!(!branch_exists(directory.path(), "feature/unmerged"));
}

// Deleting the checked-out topic branch first switches to its configured
// parent, leaving HEAD attached to a usable base after the ref is removed.
#[test]
fn switches_to_the_parent_when_deleting_the_current_branch() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "current");

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "--force", "current"],
    );
    assert!(deleted.status.success());
    assert!(!branch_exists(directory.path(), "feature/current"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "develop"
    );
}

// An initialized repository distinguishes an absent topic ref from missing
// workflow configuration and does not create state while reporting the error.
#[test]
fn reports_a_missing_topic_branch() {
    let directory = repository();
    initialize(directory.path());

    let deleted = git_flow(directory.path(), &["feature", "delete", "nonexistent"]);
    assert_eq!(deleted.status.code(), Some(5));
    assert!(
        String::from_utf8_lossy(&deleted.stderr)
            .contains("start point branch 'feature/nonexistent' does not exist")
    );
    assert!(!branch_exists(directory.path(), "feature/nonexistent"));
}

// Local deletion clears the recorded start point as well, preventing stale
// per-branch config from surviving after its Git ref is gone.
#[test]
fn removes_the_recorded_base_after_deleting_a_branch() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "with-base");
    let key = "gitflow.branch.feature/with-base.base";
    assert_eq!(
        config_value(directory.path(), key).as_deref(),
        Some("develop")
    );
    git(directory.path(), &["checkout", "develop"]);

    let deleted = git_flow(directory.path(), &["feature", "delete", "with-base"]);
    assert!(deleted.status.success());
    assert_eq!(config_value(directory.path(), key), None);
}

// Missing runtime base state is a normal cleanup case, not a deletion failure
// or an unnecessary warning.
#[test]
fn cleans_up_a_missing_base_key_without_warning() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "missing-base");
    git(
        directory.path(),
        &[
            "config",
            "--local",
            "--unset",
            "gitflow.branch.feature/missing-base.base",
        ],
    );

    let deleted = git_flow(directory.path(), &["feature", "delete", "missing-base"]);
    assert!(deleted.status.success());
    assert!(
        !String::from_utf8_lossy(&deleted.stderr)
            .contains("Warning: Failed to clean up base config")
    );
    assert!(!branch_exists(directory.path(), "feature/missing-base"));
}

// A malformed multi-value runtime key is preserved and reported as a warning,
// but it does not prevent deletion of the branch ref itself.
#[test]
fn warns_when_base_cleanup_encounters_multiple_values() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "multi-base");
    let key = "gitflow.branch.feature/multi-base.base";
    git(
        directory.path(),
        &["config", "--local", "--add", key, "other-base"],
    );

    let deleted = git_flow(directory.path(), &["feature", "delete", "multi-base"]);
    assert!(deleted.status.success());
    assert!(
        String::from_utf8_lossy(&deleted.stderr)
            .contains("Warning: Failed to clean up base config")
    );
    assert!(!branch_exists(directory.path(), "feature/multi-base"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["config", "--local", "--get-all", key]).stdout
        ),
        "develop\nother-base\n"
    );
}

// Remote deletion is opt-in and removes both the local topic ref and its
// existing remote ref when the configured remote is available.
#[test]
fn deletes_the_remote_branch_when_requested() {
    let (directory, _remote) = repository_with_remote("origin");
    start_feature(directory.path(), "remote");
    publish_feature(directory.path(), "remote");

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "remote", "--remote"],
    );
    assert!(deleted.status.success());
    assert!(!branch_exists(directory.path(), "feature/remote"));
    assert!(!remote_branch_exists(
        directory.path(),
        "origin",
        "feature/remote"
    ));
}

// The deleteRemote config key selects the remote cleanup default, while an
// explicit --no-remote remains a per-invocation override.
#[test]
fn honors_remote_deletion_configuration_and_cli_override() {
    let (enabled, _enabled_remote) = repository_with_remote("origin");
    git(
        enabled.path(),
        &["config", "gitflow.branch.feature.deleteRemote", "true"],
    );
    start_feature(enabled.path(), "configured");
    publish_feature(enabled.path(), "configured");
    let deleted = git_flow(enabled.path(), &["feature", "delete", "configured"]);
    assert!(deleted.status.success());
    assert!(!remote_branch_exists(
        enabled.path(),
        "origin",
        "feature/configured"
    ));

    let (overridden, _overridden_remote) = repository_with_remote("origin");
    git(
        overridden.path(),
        &["config", "gitflow.branch.feature.deleteRemote", "true"],
    );
    start_feature(overridden.path(), "keep-remote");
    publish_feature(overridden.path(), "keep-remote");
    let deleted = git_flow(
        overridden.path(),
        &["feature", "delete", "keep-remote", "--no-remote"],
    );
    assert!(deleted.status.success());
    assert!(remote_branch_exists(
        overridden.path(),
        "origin",
        "feature/keep-remote"
    ));
}

// Without a flag or config override, delete is local-only and leaves the
// remote branch available for collaborators who may still depend on it.
#[test]
fn keeps_the_remote_branch_by_default() {
    let (directory, _remote) = repository_with_remote("origin");
    start_feature(directory.path(), "local-only");
    publish_feature(directory.path(), "local-only");

    let deleted = git_flow(directory.path(), &["feature", "delete", "local-only"]);
    assert!(deleted.status.success());
    assert!(!branch_exists(directory.path(), "feature/local-only"));
    assert!(remote_branch_exists(
        directory.path(),
        "origin",
        "feature/local-only"
    ));
}

// A nonstandard configured remote must receive branch deletion just like
// origin, without requiring a hard-coded remote name in the command.
#[test]
fn deletes_from_the_configured_custom_remote() {
    let (directory, _remote) = repository_with_remote("upstream");
    git(directory.path(), &["config", "gitflow.origin", "upstream"]);
    start_feature(directory.path(), "custom-remote");
    git(
        directory.path(),
        &["push", "-u", "upstream", "feature/custom-remote"],
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "custom-remote", "--remote"],
    );
    assert!(deleted.status.success());
    assert!(!remote_branch_exists(
        directory.path(),
        "upstream",
        "feature/custom-remote"
    ));
}

// A requested remote deletion validates the configured remote before
// switching branches or deleting the local ref, preserving recoverability.
#[test]
fn refuses_remote_deletion_without_a_configured_remote() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "no-remote");

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "no-remote", "--remote"],
    );
    assert_eq!(deleted.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&deleted.stderr)
            .contains("No remote 'origin' configured. Cannot delete remote branch.")
    );
    assert!(branch_exists(directory.path(), "feature/no-remote"));
}

// A branch-type force default can be explicitly disabled by --no-force, so a
// caller can protect unmerged work even in a repository configured to force.
#[test]
fn no_force_overrides_the_configured_force_default() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["config", "gitflow.feature.delete.force", "true"],
    );
    start_feature(directory.path(), "protected");
    create_unmerged_commit(directory.path());

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "protected", "--no-force"],
    );
    assert!(!deleted.status.success());
    assert!(branch_exists(directory.path(), "feature/protected"));
}

// The configured force default removes an unmerged local topic branch when
// the caller does not explicitly override that policy.
#[test]
fn uses_the_configured_force_default() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["config", "gitflow.feature.delete.force", "true"],
    );
    start_feature(directory.path(), "forced");
    create_unmerged_commit(directory.path());

    let deleted = git_flow(directory.path(), &["feature", "delete", "forced"]);
    assert!(deleted.status.success());
    assert!(!branch_exists(directory.path(), "feature/forced"));
}

// Explicit --fetch overrides a false configured default and updates FETCH_HEAD
// before deletion, which lets the command inspect the configured remote state.
#[test]
fn fetches_when_requested_even_if_configured_off() {
    let (directory, _remote) = repository_with_remote("origin");
    git(
        directory.path(),
        &["config", "gitflow.feature.delete.fetch", "false"],
    );
    start_feature(directory.path(), "fetch-explicit");
    assert!(!directory.path().join(".git/FETCH_HEAD").exists());

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "fetch-explicit", "--fetch"],
    );
    assert!(deleted.status.success());
    assert!(directory.path().join(".git/FETCH_HEAD").exists());
}

// --no-fetch overrides a true configured default so deletion can proceed
// without network access when the caller intentionally opts out.
#[test]
fn skips_fetch_when_explicitly_disabled() {
    let (directory, _remote) = repository_with_remote("origin");
    git(
        directory.path(),
        &["config", "gitflow.feature.delete.fetch", "true"],
    );
    start_feature(directory.path(), "fetch-disabled");
    assert!(!directory.path().join(".git/FETCH_HEAD").exists());

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "fetch-disabled", "--no-fetch"],
    );
    assert!(deleted.status.success());
    assert!(!directory.path().join(".git/FETCH_HEAD").exists());
}
