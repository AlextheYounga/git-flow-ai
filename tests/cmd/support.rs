use std::env;
use std::fs;
use std::{
    ffi::OsStr,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn command(program: &OsStr, directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(directory);
    for (key, _) in env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG") {
            command.env_remove(key.as_ref());
        }
    }
    // Width detection reads COLUMNS only when a test sets it explicitly, so
    // an exported COLUMNS in the developer shell cannot change expectations.
    command.env_remove("COLUMNS");
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    command
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

pub(super) fn git(directory: &Path, args: &[&str]) -> Output {
    let output = command(OsStr::new("git"), directory, args).output().expect("run Git command");
    assert!(output.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
    output
}

pub(super) fn git_with_env(directory: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut git_command = command(OsStr::new("git"), directory, args);
    for (key, value) in env {
        git_command.env(key, value);
    }
    let output = git_command.output().expect("run Git command");
    assert!(output.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
    output
}

pub(super) fn git_flow(directory: &Path, args: &[&str]) -> Output {
    git_flow_with_env(directory, args, &[])
}

pub(super) fn git_flow_with_env(directory: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = command(OsStr::new(env!("CARGO_BIN_EXE_git-flow")), directory, args);
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("run git-flow command")
}

pub(super) fn git_flow_with_input(directory: &Path, args: &[&str], input: &str) -> Output {
    let mut child = command(OsStr::new(env!("CARGO_BIN_EXE_git-flow")), directory, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start git-flow command");
    child.stdin.take().expect("open git-flow stdin").write_all(input.as_bytes()).expect("write git-flow input");
    child.wait_with_output().expect("wait for git-flow command")
}

pub(super) fn config_value(directory: &Path, key: &str) -> Option<String> {
    let output = command(OsStr::new("git"), directory, &["config", "--local", "--get", key])
        .output()
        .expect("read Git config value");
    if output.status.code() == Some(1) {
        return None;
    }
    assert!(output.status.success(), "git config --get {key} failed: {}", String::from_utf8_lossy(&output.stderr));
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(super) fn repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("create repository directory");
    git(directory.path(), &["init", "--initial-branch=main"]);
    git(directory.path(), &["config", "user.name", "Test User"]);
    git(directory.path(), &["config", "user.email", "test@example.com"]);
    fs::write(directory.path().join("README.md"), "# Test repository").expect("write initial file");
    git(directory.path(), &["add", "README.md"]);
    git(directory.path(), &["commit", "-m", "Initial commit"]);
    directory
}

pub(super) fn initialize(directory: &Path) {
    let output = git_flow(directory, &["init", "--defaults"]);
    assert!(output.status.success(), "git-flow init failed: {}", String::from_utf8_lossy(&output.stderr));
}

pub(super) fn allow_unsafe_merge(directory: &Path) {
    git(directory, &["config", "gitflow.merge.allowUnsafe", "true"]);
}

pub(super) fn repository_with_remote(remote_name: &str) -> (tempfile::TempDir, tempfile::TempDir) {
    let directory = repository();
    initialize(directory.path());
    let remote = tempfile::tempdir().expect("create bare remote directory");
    git(remote.path(), &["init", "--bare", "--initial-branch=main"]);
    let remote_path = remote.path().to_str().expect("UTF-8 temporary path");
    git(directory.path(), &["remote", "add", remote_name, remote_path]);
    git(directory.path(), &["push", remote_name, "main", "develop"]);
    (directory, remote)
}

pub(super) fn branch_exists(directory: &Path, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    command(OsStr::new("git"), directory, &["show-ref", "--verify", "--quiet", &reference])
        .status()
        .expect("check branch ref")
        .success()
}
