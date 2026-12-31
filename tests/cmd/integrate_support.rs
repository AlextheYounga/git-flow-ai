use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use super::support::{allow_unsafe_merge, git, git_flow, initialize, repository};

pub(super) fn setup() -> tempfile::TempDir {
    let directory = repository();
    initialize(directory.path());
    directory
}

pub(super) fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

pub(super) fn assert_success(output: &Output, operation: &str) {
    assert!(
        output.status.success(),
        "{operation} failed: {}",
        output_text(output)
    );
}

pub(super) fn commit_on(
    directory: &Path,
    branch: &str,
    file: &str,
    contents: &str,
    message: &str,
) -> String {
    git(directory, &["checkout", branch]);
    std::fs::write(directory.join(file), contents).expect("write commit file");
    git(directory, &["add", file]);
    git(directory, &["commit", "-m", message]);
    branch_tip(directory, "HEAD")
}

pub(super) fn branch_tip(directory: &Path, branch: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["rev-parse", branch]).stdout)
        .trim()
        .to_owned()
}

pub(super) fn is_ancestor(directory: &Path, ancestor: &str, descendant: &str) -> bool {
    Command::new("git")
        .args(["merge-base", "--is-ancestor", ancestor, descendant])
        .current_dir(directory)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env(
            "GIT_CONFIG_SYSTEM",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .status()
        .expect("check branch ancestry")
        .success()
}

pub(super) fn merge_count(directory: &Path, branch: &str) -> usize {
    String::from_utf8_lossy(&git(directory, &["rev-list", "--merges", "--count", branch]).stdout)
        .trim()
        .parse()
        .expect("parse merge count")
}

pub(super) fn parent_count(directory: &Path, branch: &str) -> usize {
    String::from_utf8_lossy(&git(directory, &["rev-list", "--parents", "-n", "1", branch]).stdout)
        .split_whitespace()
        .count()
        - 1
}

pub(super) fn tag_exists(directory: &Path, name: &str) -> bool {
    let output = git(directory, &["tag", "--list", name]);
    String::from_utf8_lossy(&output.stdout).trim() == name
}

pub(super) fn tag_is_annotated(directory: &Path, name: &str) -> bool {
    String::from_utf8_lossy(&git(directory, &["cat-file", "-t", name]).stdout).trim() == "tag"
}

pub(super) fn tag_message(directory: &Path, name: &str) -> String {
    String::from_utf8_lossy(
        &git(directory, &["tag", "--list", "--format=%(contents)", name]).stdout,
    )
    .into_owned()
}

pub(super) fn merge_state_path(directory: &Path) -> PathBuf {
    directory
        .join(".git")
        .join("gitflow")
        .join("state")
        .join("merge.json")
}

pub(super) fn setup_parent_conflict() -> tempfile::TempDir {
    let directory = setup();
    commit_on(
        directory.path(),
        "main",
        "conflict.txt",
        "base\n",
        "base conflict file",
    );
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["merge", "main"]);
    commit_on(
        directory.path(),
        "main",
        "conflict.txt",
        "main version\n",
        "change on main",
    );
    commit_on(
        directory.path(),
        "develop",
        "conflict.txt",
        "develop version\n",
        "change on develop",
    );
    directory
}

pub(super) fn begin_conflicting_integrate(directory: &Path, args: &[&str]) -> Output {
    allow_unsafe_merge(directory);
    let output = git_flow(directory, args);
    assert_eq!(
        output.status.code(),
        Some(3),
        "expected integration conflict: {}",
        output_text(&output)
    );
    output
}

pub(super) fn clone_remote(source: &Path, destination: &Path) {
    let source = source.to_str().expect("UTF-8 remote path");
    let destination = destination.to_str().expect("UTF-8 clone path");
    git(
        destination_path_parent(destination),
        &["clone", source, destination],
    );
    git(
        Path::new(destination),
        &["config", "user.name", "Test User"],
    );
    git(
        Path::new(destination),
        &["config", "user.email", "test@example.com"],
    );
}

fn destination_path_parent(destination: &str) -> &Path {
    Path::new(destination)
        .parent()
        .expect("clone destination has a parent")
}
