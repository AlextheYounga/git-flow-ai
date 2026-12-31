use std::{
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

use super::support::git;

pub(super) const HARNESS_MARKERS: [&str; 3] =
    ["OPENCODE", "OPENCODE_SESSION_ID", "CLAUDE_CODE_SESSION_ID"];

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn base_command(directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_git-flow"));
    command.args(args).current_dir(directory);
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        let is_harness_marker = HARNESS_MARKERS.iter().any(|marker| key == *marker);
        if key.starts_with("GIT_CONFIG")
            || is_harness_marker
            || key == "GIT_FLOW_ASSUME_INTERACTIVE"
        {
            command.env_remove(key.as_ref());
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_SYSTEM", null_device());
    command
}

pub(super) fn git_flow_with_env(directory: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = base_command(directory, args);
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("run git-flow command")
}

pub(super) fn git_flow(directory: &Path, args: &[&str]) -> Output {
    git_flow_with_env(directory, args, &[])
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) fn script_available() -> bool {
    Command::new("script")
        .arg("--version")
        .output()
        .is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("util-linux")
        })
}

pub(super) fn git_flow_in_pty(
    directory: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    input: &[u8],
) -> Output {
    let mut words = vec![shell_quote(env!("CARGO_BIN_EXE_git-flow"))];
    words.extend(args.iter().map(|arg| shell_quote(arg)));
    let command_line = words.join(" ");

    let mut command = Command::new("script");
    command
        .args(["-qec", &command_line, "/dev/null"])
        .current_dir(directory)
        .env("TERM", "xterm")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_SYSTEM", null_device());
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        let is_harness_marker = HARNESS_MARKERS.iter().any(|marker| key == *marker);
        if key.starts_with("GIT_CONFIG")
            || is_harness_marker
            || key == "GIT_FLOW_ASSUME_INTERACTIVE"
        {
            command.env_remove(key.as_ref());
        }
    }
    for (key, value) in env {
        command.env(key, value);
    }

    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start git-flow in a pseudo-terminal");
    let mut stdin = child.stdin.take().expect("pseudo-terminal stdin");
    stdin.write_all(input).expect("write pseudo-terminal input");
    drop(stdin);
    child
        .wait_with_output()
        .expect("wait for pseudo-terminal command")
}

// Attach exact bytes (including missing trailing newlines and blank lines) by
// hashing a temporary file and copying that blob as the note.
pub(super) fn set_note_content(
    directory: &Path,
    notes_ref: Option<&str>,
    revision: &str,
    content: &str,
) {
    let mut file = tempfile::NamedTempFile::new().expect("create temporary note file");
    file.write_all(content.as_bytes())
        .expect("write temporary note file");
    let blob = String::from_utf8(
        git(
            directory,
            &[
                "hash-object",
                "-w",
                file.path().to_str().expect("UTF-8 note path"),
            ],
        )
        .stdout,
    )
    .expect("hash-object output is UTF-8")
    .trim()
    .to_owned();
    add_note_from_object(directory, notes_ref, revision, &blob);
}

pub(super) fn set_note_message(
    directory: &Path,
    notes_ref: Option<&str>,
    revision: &str,
    message: &str,
) {
    let mut arguments = vec!["notes".to_owned()];
    if let Some(notes_ref) = notes_ref {
        arguments.push(format!("--ref={notes_ref}"));
    }
    arguments.extend([
        "add".to_owned(),
        "-f".to_owned(),
        "-m".to_owned(),
        message.to_owned(),
        revision.to_owned(),
    ]);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    git(directory, &arguments);
}

fn add_note_from_object(directory: &Path, notes_ref: Option<&str>, revision: &str, blob: &str) {
    let mut arguments = vec!["notes".to_owned()];
    if let Some(notes_ref) = notes_ref {
        arguments.push(format!("--ref={notes_ref}"));
    }
    arguments.extend([
        "add".to_owned(),
        "-f".to_owned(),
        "-C".to_owned(),
        blob.to_owned(),
        revision.to_owned(),
    ]);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    git(directory, &arguments);
}

pub(super) fn show_note(directory: &Path, notes_ref: Option<&str>, revision: &str) -> String {
    let mut arguments = vec!["notes".to_owned()];
    if let Some(notes_ref) = notes_ref {
        arguments.push(format!("--ref={notes_ref}"));
    }
    arguments.extend(["show".to_owned(), revision.to_owned()]);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    String::from_utf8(git(directory, &arguments).stdout)
        .expect("note output is UTF-8")
        .trim()
        .to_owned()
}

pub(super) fn ref_value(directory: &Path, reference: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", reference])
        .current_dir(directory)
        .output()
        .expect("run git rev-parse");
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(super) fn revision(directory: &Path, revision: &str) -> String {
    String::from_utf8(git(directory, &["rev-parse", revision]).stdout)
        .expect("rev-parse output is UTF-8")
        .trim()
        .to_owned()
}

pub(super) fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
