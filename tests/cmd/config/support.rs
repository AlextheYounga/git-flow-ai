use std::{
    ffi::OsStr,
    path::Path,
    process::{Command, Output},
};

fn isolated_command(program: &OsStr, directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(directory);
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG") {
            command.env_remove(key.as_ref());
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_SYSTEM", null_device());
    command
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

pub(super) fn run_git(directory: &Path, args: &[&str]) -> Output {
    let output = git_output(directory, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

pub(super) fn git_output(directory: &Path, args: &[&str]) -> Output {
    isolated_command(OsStr::new("git"), directory, args)
        .output()
        .expect("run Git command")
}

pub(super) fn run_git_with_global_config(
    directory: &Path,
    args: &[&str],
    global_config: &Path,
) -> Output {
    isolated_command(OsStr::new("git"), directory, args)
        .env("GIT_CONFIG_GLOBAL", global_config)
        .output()
        .expect("run Git command with isolated global config")
}

pub(super) fn run_git_flow(directory: &Path, args: &[&str]) -> Output {
    isolated_command(OsStr::new(env!("CARGO_BIN_EXE_git-flow")), directory, args)
        .output()
        .expect("run git-flow command")
}

pub(super) fn run_git_flow_with_global_config(
    directory: &Path,
    args: &[&str],
    global_config: &Path,
) -> Output {
    isolated_command(OsStr::new(env!("CARGO_BIN_EXE_git-flow")), directory, args)
        .env("GIT_CONFIG_GLOBAL", global_config)
        .output()
        .expect("run git-flow command with isolated global config")
}

pub(super) fn committed_repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("create repository directory");
    run_git(directory.path(), &["init", "--initial-branch=main"]);
    run_git(directory.path(), &["config", "user.name", "Test User"]);
    run_git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    std::fs::write(directory.path().join("README.md"), "# Test repository")
        .expect("write initial file");
    run_git(directory.path(), &["add", "README.md"]);
    run_git(directory.path(), &["commit", "-m", "Initial commit"]);
    directory
}

pub(super) fn clear_local_gitflow_config(directory: &Path) {
    run_git(
        directory,
        &["config", "--local", "--remove-section", "gitflow"],
    );
    for branch in [
        "main", "develop", "feature", "fix", "refactor", "release", "hotfix", "support",
    ] {
        let section = format!("gitflow.branch.{branch}");
        run_git(
            directory,
            &["config", "--local", "--remove-section", &section],
        );
    }
}
