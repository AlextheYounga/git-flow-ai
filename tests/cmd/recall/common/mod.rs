use crate::support;
use std::path;
use std::process::Output;

use serde_json::Value;
use tempfile::TempDir;

pub(crate) fn run_git(directory: &path::Path, args: &[&str]) -> Output {
    support::git(directory, args)
}

pub(crate) fn repository() -> TempDir {
    let directory = tempfile::tempdir().expect("temporary repository should be created");
    run_git(directory.path(), &["init", "-q", "--initial-branch=main"]);
    run_git(directory.path(), &["config", "user.name", "Recall test"]);
    run_git(directory.path(), &["config", "user.email", "recall-test@example.invalid"]);
    directory
}

pub(crate) fn commit(directory: &path::Path, subject: &str) -> String {
    run_git(directory, &["add", "-A"]);
    run_git(directory, &["commit", "-q", "-m", subject]);
    head(directory)
}

pub(crate) fn commit_at(directory: &path::Path, subject: &str, seconds: i64) -> String {
    run_git(directory, &["add", "-A"]);
    let date = format!("@{seconds} +0000");
    let output = support::git_with_env(
        directory,
        &["commit", "-q", "-m", subject],
        &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)],
    );
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    head(directory)
}

pub(crate) fn head(directory: &path::Path) -> String {
    String::from_utf8(run_git(directory, &["rev-parse", "HEAD"]).stdout)
        .expect("object id should be UTF-8")
        .trim()
        .to_owned()
}

pub(crate) fn recall_raw(directory: &path::Path, args: &[&str]) -> Output {
    let mut recall_args = vec!["recall"];
    recall_args.extend_from_slice(args);
    support::git_flow(directory, &recall_args)
}

pub(crate) fn recall_output(directory: &path::Path, args: &[&str]) -> Output {
    let output = recall_raw(directory, args);
    assert!(output.status.success(), "git flow recall {:?} failed: {}", args, String::from_utf8_lossy(&output.stderr));
    output
}

pub(crate) fn recall(directory: &path::Path, args: &[&str]) -> Value {
    let output = recall_output(directory, args);
    serde_json::from_slice(&output.stdout).expect("JSON output should be valid")
}
