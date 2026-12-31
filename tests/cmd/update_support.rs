use std::{
    path::Path,
    process::{Command, Output},
};

use super::support::{allow_unsafe_merge, git, git_flow, initialize, repository};

pub(super) fn start_topic(directory: &Path, branch_type: &str, name: &str) {
    let started = git_flow(
        directory,
        &[branch_type, "start", name, "--no-fetch", "--no-note"],
    );
    assert!(
        started.status.success(),
        "topic start failed: {}",
        output_text(&started)
    );
}

pub(super) fn commit_file(
    directory: &Path,
    branch: &str,
    file: &str,
    contents: &str,
    message: &str,
) {
    git(directory, &["checkout", branch]);
    std::fs::write(directory.join(file), contents).expect("write commit file");
    git(directory, &["add", file]);
    git(directory, &["commit", "-m", message]);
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

pub(super) fn branch_tip(directory: &Path, branch: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["rev-parse", branch]).stdout)
        .trim()
        .to_owned()
}

pub(super) fn setup_topic_conflict(strategy: &str) -> tempfile::TempDir {
    let directory = repository();
    initialize(directory.path());
    allow_unsafe_merge(directory.path());
    git(
        directory.path(),
        &[
            "config",
            "gitflow.branch.feature.downstreamStrategy",
            strategy,
        ],
    );
    start_topic(directory.path(), "feature", "x");
    commit_file(
        directory.path(),
        "feature/x",
        "conflict.txt",
        "feature version\n",
        "feature change",
    );
    commit_file(
        directory.path(),
        "develop",
        "conflict.txt",
        "develop version\n",
        "develop change",
    );
    directory
}

pub(super) fn setup_topic_update_conflict(strategy: &str) -> tempfile::TempDir {
    let directory = setup_topic_conflict(strategy);
    git(directory.path(), &["checkout", "feature/x"]);
    begin_topic_update_conflict(directory.path(), &["feature", "update", "x"]);
    directory
}

pub(super) fn begin_topic_update_conflict(directory: &Path, arguments: &[&str]) -> Output {
    let started = git_flow(directory, arguments);
    assert_eq!(
        started.status.code(),
        Some(3),
        "expected unresolved update conflict: {}",
        output_text(&started)
    );
    started
}

pub(super) fn merge_state_path(directory: &Path) -> std::path::PathBuf {
    directory
        .join(".git")
        .join("gitflow")
        .join("state")
        .join("merge.json")
}

pub(super) fn merge_in_progress(directory: &Path) -> bool {
    directory.join(".git").join("MERGE_HEAD").exists()
}

pub(super) fn rebase_in_progress(directory: &Path) -> bool {
    directory.join(".git").join("rebase-merge").exists()
        || directory.join(".git").join("rebase-apply").exists()
}

pub(super) fn git_command(directory: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .args(args)
        .current_dir(directory)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env(
            "GIT_CONFIG_SYSTEM",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .expect("run Git command")
}

pub(super) fn setup_base_update_conflict() -> tempfile::TempDir {
    let directory = repository();
    initialize(directory.path());
    allow_unsafe_merge(directory.path());
    commit_file(
        directory.path(),
        "main",
        "conflict.txt",
        "main version\n",
        "main change",
    );
    commit_file(
        directory.path(),
        "develop",
        "conflict.txt",
        "develop version\n",
        "develop change",
    );
    begin_topic_update_conflict(directory.path(), &["update"]);
    directory
}
