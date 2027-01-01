use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub(super) fn install_hook(directory: &Path, name: &str, script: &str) {
    install_existing_hook(directory, name, script);
}

pub(super) fn install_existing_hook(repo: &Path, name: &str, script: &str) -> PathBuf {
    let hooks = repo.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("create repository hooks directory");
    let path = hooks.join(name);
    fs::write(&path, script).expect("write hook script");
    make_executable(&path);
    path
}

pub(super) fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = fs::metadata(path).expect("read file metadata").permissions();
        permissions.set_mode(permissions.mode() | 0o111);
        fs::set_permissions(path, permissions).expect("make file executable");
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub(super) fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

pub(super) fn ok(output: &Output) -> String {
    assert!(output.status.success(), "command failed: {}", text(output));
    text(output)
}

pub(super) fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

pub(super) fn run_program(program: &Path, directory: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(program);
    command.args(args).current_dir(directory);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_CONFIG") {
            command.env_remove(key);
        }
    }
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run program")
}

pub(super) fn git_attempt(directory: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new("git");
    command.args(args).current_dir(directory);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_CONFIG") {
            command.env_remove(key);
        }
    }
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run git command")
}

pub(super) fn run_hook(hook: &Path, repo: &Path, args: &[&str], stdin: Option<&[u8]>, envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(hook);
    command.args(args).current_dir(repo);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_CONFIG") {
            command.env_remove(key);
        }
    }
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    for (key, value) in envs {
        command.env(key, value);
    }
    let Some(input) = stdin else {
        return command.output().expect("run installed hook");
    };
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().expect("start installed hook");
    child.stdin.take().expect("open hook stdin").write_all(input).expect("write hook stdin");
    child.wait_with_output().expect("wait for installed hook")
}

pub(super) fn head(directory: &Path) -> String {
    String::from_utf8_lossy(&super::support::git(directory, &["rev-parse", "HEAD"]).stdout).trim().to_owned()
}
