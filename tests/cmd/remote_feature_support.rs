use std::path::Path;

use super::{
    integrate_support::{commit_on, output_text},
    support::{git, git_flow, repository_with_remote},
};

pub(super) fn setup_with_tracking_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let (directory, remote) = repository_with_remote("origin");
    git(
        directory.path(),
        &["branch", "--set-upstream-to=origin/develop", "develop"],
    );
    (directory, remote)
}

pub(super) fn create_pushed_feature(directory: &Path, name: &str) {
    let started = git_flow(
        directory,
        &["feature", "start", name, "--no-fetch", "--no-note"],
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        output_text(&started)
    );
    let branch = format!("feature/{name}");
    commit_on(
        directory,
        &branch,
        "feature.txt",
        "feature content\n",
        "feature change",
    );
    git(directory, &["push", "--set-upstream", "origin", &branch]);
}

pub(super) fn push_remote_commit(remote: &Path, branch: &str, file: &str, message: &str) {
    let clone = tempfile::tempdir().expect("create remote clone");
    git(
        clone.path(),
        &["clone", remote.to_str().expect("UTF-8 remote path"), "."],
    );
    git(clone.path(), &["config", "user.name", "Test User"]);
    git(clone.path(), &["config", "user.email", "test@example.com"]);
    git(
        clone.path(),
        &["checkout", "--track", &format!("origin/{branch}")],
    );
    std::fs::write(clone.path().join(file), format!("{message}\n"))
        .expect("write remote commit file");
    git(clone.path(), &["add", file]);
    git(clone.path(), &["commit", "-m", message]);
    git(clone.path(), &["push", "origin", branch]);
}

pub(super) fn delete_remote_branch(remote: &Path, branch: &str) {
    let clone = tempfile::tempdir().expect("create remote clone");
    git(
        clone.path(),
        &["clone", remote.to_str().expect("UTF-8 remote path"), "."],
    );
    git(clone.path(), &["push", "origin", "--delete", branch]);
}
