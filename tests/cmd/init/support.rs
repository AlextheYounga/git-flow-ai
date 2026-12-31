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
        if key.starts_with("GIT_CONFIG") || key == "GIT_FLOW_ASSUME_INTERACTIVE" {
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
    let output = isolated_command(OsStr::new("git"), directory, args)
        .output()
        .expect("run Git command");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

pub(super) fn run_git_flow(directory: &Path, args: &[&str]) -> Output {
    run_git_flow_with_env(directory, args, &[])
}

pub(super) fn run_git_flow_with_env(
    directory: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Output {
    let mut command = isolated_command(OsStr::new(env!("CARGO_BIN_EXE_git-flow")), directory, args);
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("run git-flow command")
}

pub(super) fn config_value(directory: &Path, key: &str) -> String {
    let output = isolated_command(
        OsStr::new("git"),
        directory,
        &["config", "--local", "--get", key],
    )
    .output()
    .expect("read local Git config");
    if output.status.success() {
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    } else {
        String::new()
    }
}

pub(super) fn file_config_value(directory: &Path, file: &Path, key: &str) -> String {
    let output = isolated_command(
        OsStr::new("git"),
        directory,
        &[
            "config",
            "--file",
            file.to_str().expect("UTF-8 test path"),
            "--get",
            key,
        ],
    )
    .output()
    .expect("read file-scoped Git config");
    if output.status.success() {
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    } else {
        String::new()
    }
}

pub(super) fn branch_exists(directory: &Path, name: &str) -> bool {
    let reference = format!("refs/heads/{name}");
    isolated_command(
        OsStr::new("git"),
        directory,
        &["show-ref", "--verify", "--quiet", &reference],
    )
    .status()
    .expect("check branch ref")
    .success()
}

pub(super) fn seed_global_identity(file: &Path) {
    let directory = file.parent().expect("global config has parent directory");
    let path = file.to_str().expect("UTF-8 test path");
    for (key, value) in [
        ("user.name", "Test User"),
        ("user.email", "test@example.com"),
    ] {
        let output = isolated_command(
            OsStr::new("git"),
            directory,
            &["config", "--file", path, key, value],
        )
        .output()
        .expect("seed isolated global Git config");
        assert!(
            output.status.success(),
            "git config --file failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

pub(super) fn seed_config(file: &Path, key: &str, value: &str) {
    let directory = file.parent().expect("config file has parent directory");
    let path = file.to_str().expect("UTF-8 test path");
    let output = isolated_command(
        OsStr::new("git"),
        directory,
        &["config", "--file", path, key, value],
    )
    .output()
    .expect("seed isolated Git config");
    assert!(
        output.status.success(),
        "git config --file failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn config_env(file: &Path) -> [(&'static str, String); 2] {
    [
        (
            "GIT_CONFIG_GLOBAL",
            file.to_str().expect("UTF-8 test path").to_owned(),
        ),
        ("GIT_CONFIG_SYSTEM", null_device().to_owned()),
    ]
}

pub(super) fn borrowed_env<'a>(env: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    env.iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect()
}
