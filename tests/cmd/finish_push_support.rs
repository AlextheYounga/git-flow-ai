use std::path::Path;

use super::{
    integrate_support::{branch_tip, commit_on, output_text},
    support::{git, git_flow, repository, repository_with_remote},
};

pub(super) fn setup_single_track_with_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let directory = repository();
    let initialized = git_flow(directory.path(), &["init", "--preset=github"]);
    assert!(
        initialized.status.success(),
        "GitHub preset initialization failed: {}",
        output_text(&initialized)
    );

    let remote = tempfile::tempdir().expect("create bare remote directory");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    git(
        directory.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("UTF-8 remote path"),
        ],
    );
    git(directory.path(), &["push", "-u", "origin", "main"]);
    (directory, remote)
}

pub(super) fn setup_single_track_without_remote() -> tempfile::TempDir {
    let directory = repository();
    let initialized = git_flow(directory.path(), &["init", "--preset=github"]);
    assert!(
        initialized.status.success(),
        "GitHub preset initialization failed: {}",
        output_text(&initialized)
    );
    directory
}

pub(super) fn create_topic_commit(
    directory: &Path,
    branch_type: &str,
    name: &str,
    file: &str,
    content: &str,
) {
    let started = git_flow(directory, &[branch_type, "start", name, "--no-fetch"]);
    assert!(
        started.status.success(),
        "topic start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory,
        &format!("{branch_type}/{name}"),
        file,
        content,
        &format!("Add {file}"),
    );
}

pub(super) fn commits_ahead_of_remote(directory: &Path, branch: &str) -> usize {
    git(directory, &["fetch", "origin"]);
    let range = format!("origin/{branch}..{branch}");
    String::from_utf8_lossy(&git(directory, &["rev-list", "--count", &range]).stdout)
        .trim()
        .parse()
        .expect("parse ahead commit count")
}

pub(super) fn branch_matches_remote(directory: &Path, branch: &str) -> bool {
    git(directory, &["fetch", "origin"]);
    branch_tip(directory, branch) == branch_tip(directory, &format!("origin/{branch}"))
}

pub(super) fn remote_branch_exists(directory: &Path, branch: &str) -> bool {
    !git(
        directory,
        &[
            "ls-remote",
            "--heads",
            "origin",
            &format!("refs/heads/{branch}"),
        ],
    )
    .stdout
    .is_empty()
}

pub(super) fn remote_tag_exists(directory: &Path, tag: &str) -> bool {
    !git(
        directory,
        &["ls-remote", "--tags", "origin", &format!("refs/tags/{tag}")],
    )
    .stdout
    .is_empty()
}

pub(super) fn setup_avh_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let directory = repository();
    for (key, value) in [
        ("gitflow.branch.master", "main"),
        ("gitflow.branch.develop", "develop"),
        ("gitflow.prefix.feature", "feature/"),
        ("gitflow.prefix.release", "release/"),
        ("gitflow.prefix.hotfix", "hotfix/"),
        ("gitflow.prefix.support", "support/"),
        ("gitflow.origin", "origin"),
    ] {
        git(directory.path(), &["config", key, value]);
    }
    git(directory.path(), &["checkout", "-b", "develop"]);
    git(directory.path(), &["checkout", "main"]);

    let remote = tempfile::tempdir().expect("create bare remote directory");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    git(
        directory.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("UTF-8 remote path"),
        ],
    );
    git(directory.path(), &["push", "-u", "origin", "main"]);
    git(directory.path(), &["push", "-u", "origin", "develop"]);
    (directory, remote)
}

pub(super) fn setup_classic_with_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    repository_with_remote("origin")
}
