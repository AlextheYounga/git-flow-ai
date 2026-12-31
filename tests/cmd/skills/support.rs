use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(crate) use crate::support::repository;

pub(crate) const SKILL_NAMES: [&str; 2] = ["contextual-commits", "git-flow"];

// Skill installation touches the caller's home directory, so every scenario
// runs the binary with HOME pointed at an isolated temporary directory and
// inspects files under that fake home instead of the developer's real one.
pub(crate) fn home() -> tempfile::TempDir {
    tempfile::tempdir().expect("create isolated home directory")
}

pub(crate) fn run(directory: &Path, home: &Path, args: &[&str]) -> Output {
    base_command(directory, args, Some(home)).output().expect("run git-flow command")
}

pub(crate) fn skills_directory(home: &Path) -> PathBuf {
    home.join(".agents").join("skills")
}

pub(crate) fn skill_path(home: &Path, name: &str, relative: &str) -> PathBuf {
    skills_directory(home).join(name).join(relative)
}

pub(crate) fn skill_file(home: &Path, name: &str) -> PathBuf {
    skill_path(home, name, "SKILL.md")
}

pub(crate) fn read_skill(path: &Path) -> String {
    fs::read_to_string(path).expect("read installed skill")
}

pub(crate) fn write_skill(home: &Path, name: &str, content: &str) {
    let entry = skills_directory(home).join(name);
    fs::create_dir_all(&entry).expect("create skill entry");
    fs::write(entry.join("SKILL.md"), content).expect("write skill content");
}

// The bundle is compiled into the binary, but the debug build reads the source
// folder at runtime, so tests compare installed files against the same source
// documents to catch mangled copies rather than trusting the engine's own
// comparison against itself.
pub(crate) fn bundled_file(name: &str, relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills").join(name).join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read bundled {}: {error}", path.display()))
}

pub(crate) fn bundled(name: &str) -> String {
    bundled_file(name, "SKILL.md")
}

fn base_command(directory: &Path, args: &[&str], home: Option<&Path>) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_git-flow"));
    command.args(args).current_dir(directory);
    for (key, _) in env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_CONFIG") {
            command.env_remove(key.as_ref());
        }
    }
    command.env("GIT_CONFIG_GLOBAL", null_device()).env("GIT_CONFIG_SYSTEM", null_device());
    if let Some(home) = home {
        command.env("HOME", home);
    }
    command
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}
