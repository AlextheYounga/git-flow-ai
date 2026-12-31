use std::{
    env, fs,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
};

use super::{
    notes_support::{git_flow_in_pty, script_available},
    support::{branch_exists, git_flow_with_env, initialize, repository},
};

fn install_clipboard_shim(directory: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;

    let path = directory.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}")).expect("write clipboard shim");
    let mut permissions = fs::metadata(&path).expect("read clipboard shim metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&path, permissions).expect("make clipboard shim executable");
}

fn path_with_prepended(directory: &Path) -> String {
    let mut paths = vec![directory.to_path_buf()];
    if let Some(existing) = env::var_os("PATH") {
        paths.extend(env::split_paths(&existing));
    }
    env::join_paths(paths).expect("join test PATH").to_string_lossy().into_owned()
}

fn combined(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

// Starting a branch prints a starter prompt and --clipboard copies its exact
// single-line text without a trailing newline, so it can be pasted at any
// position in a session prompt.
#[test]
fn clipboard_flag_copies_the_branch_starter_prompt() {
    let directory = repository();
    initialize(directory.path());
    let shims = tempfile::tempdir().expect("create clipboard shim directory");
    install_clipboard_shim(shims.path(), "wl-copy", "cat > \"$CLIPBOARD_CAPTURE\"\n");
    let path = path_with_prepended(shims.path());
    let capture = shims.path().join("copied.txt");
    let capture_arg = capture.to_str().expect("UTF-8 capture path");

    let started = git_flow_with_env(
        directory.path(),
        &["feature", "start", "clipboard-prompt", "--no-fetch", "--no-note", "--clipboard"],
        &[("PATH", &path), ("CLIPBOARD_CAPTURE", capture_arg)],
    );
    let text = combined(&started);
    assert!(started.status.success(), "start failed: {text}");
    assert!(branch_exists(directory.path(), "feature/clipboard-prompt"));
    let stdout = String::from_utf8_lossy(&started.stdout);
    assert!(stdout.lines().any(|line| line == "Branch: feature/clipboard-prompt"), "{text}");
    assert!(stdout.contains("Copied starter prompt to clipboard"), "{text}");
    assert_eq!(fs::read_to_string(&capture).expect("read captured clipboard text"), "Branch: feature/clipboard-prompt");
}

// A worktree start includes the resolved checkout path in the starter prompt,
// so the pasted text directs a new session to the isolated worktree.
#[test]
fn worktree_starter_prompt_includes_the_absolute_worktree_path() {
    let directory = repository();
    initialize(directory.path());
    let shims = tempfile::tempdir().expect("create clipboard shim directory");
    install_clipboard_shim(shims.path(), "wl-copy", "cat > \"$CLIPBOARD_CAPTURE\"\n");
    let path = path_with_prepended(shims.path());
    let capture = shims.path().join("copied.txt");
    let capture_arg = capture.to_str().expect("UTF-8 capture path");

    let started = git_flow_with_env(
        directory.path(),
        &["feature", "start", "worktree-prompt", "--worktree", "--no-fetch", "--no-note", "--clipboard"],
        &[("PATH", &path), ("CLIPBOARD_CAPTURE", capture_arg)],
    );
    let text = combined(&started);
    assert!(started.status.success(), "start failed: {text}");
    let worktree = directory.path().join(".worktrees/feature/worktree-prompt");
    let expected = format!("Branch: feature/worktree-prompt · Worktree: {}", worktree.display());
    assert!(String::from_utf8_lossy(&started.stdout).lines().any(|line| line == expected), "{text}");
    assert_eq!(fs::read_to_string(&capture).expect("read captured clipboard text"), expected);
}

// Piped runs and agent pseudo-terminals print the starter prompt for callers or
// logs but must not replace the clipboard belonging to a human session.
#[test]
fn starter_prompt_does_not_touch_clipboard_without_a_human_terminal() {
    let directory = repository();
    initialize(directory.path());
    let shims = tempfile::tempdir().expect("create clipboard shim directory");
    install_clipboard_shim(shims.path(), "wl-copy", "cat > \"$CLIPBOARD_CAPTURE\"\n");
    let path = path_with_prepended(shims.path());
    let piped_capture = shims.path().join("piped.txt");
    let piped_capture_arg = piped_capture.to_str().expect("UTF-8 piped capture path");

    let piped = git_flow_with_env(
        directory.path(),
        &["feature", "start", "piped-starter", "--no-fetch", "--no-note"],
        &[("PATH", &path), ("CLIPBOARD_CAPTURE", piped_capture_arg)],
    );
    let piped_text = combined(&piped);
    assert!(piped.status.success(), "piped start failed: {piped_text}");
    assert!(
        String::from_utf8_lossy(&piped.stdout).lines().any(|line| line == "Branch: feature/piped-starter"),
        "{piped_text}"
    );
    assert!(!piped_capture.exists(), "piped start invoked the clipboard shim");
    assert!(!piped_text.contains("Warning: could not copy"), "{piped_text}");
    assert!(!piped_text.contains("Copied starter prompt"), "{piped_text}");

    if !script_available() {
        eprintln!("skipping agent terminal starter prompt check: util-linux script is not available");
        return;
    }
    let agent_capture = shims.path().join("agent.txt");
    let agent_capture_arg = agent_capture.to_str().expect("UTF-8 agent capture path");
    let agent = git_flow_in_pty(
        directory.path(),
        &["feature", "start", "agent-starter", "--no-fetch", "--no-note"],
        &[("PATH", &path), ("CLIPBOARD_CAPTURE", agent_capture_arg), ("OPENCODE", "1")],
        b"",
    );
    let agent_text = combined(&agent);
    assert!(agent.status.success(), "agent terminal start failed: {agent_text}");
    assert!(
        String::from_utf8_lossy(&agent.stdout).lines().any(|line| line == "Branch: feature/agent-starter"),
        "{agent_text}"
    );
    assert!(!agent_capture.exists(), "agent terminal start invoked the clipboard shim");
    assert!(!agent_text.contains("Warning: could not copy"), "{agent_text}");
    assert!(!agent_text.contains("Copied starter prompt"), "{agent_text}");
}

// A human terminal copies the starter prompt by default, while --no-clipboard
// skips the clipboard without suppressing the printed prompt.
#[test]
fn starter_prompt_copies_by_default_in_a_human_terminal_and_no_clipboard_opts_out() {
    if !script_available() {
        eprintln!("skipping terminal starter prompt copy: util-linux script is not available");
        return;
    }
    let directory = repository();
    initialize(directory.path());
    let shims = tempfile::tempdir().expect("create clipboard shim directory");
    install_clipboard_shim(shims.path(), "wl-copy", "cat > \"$CLIPBOARD_CAPTURE\"\n");
    let path = path_with_prepended(shims.path());

    let copied_capture = shims.path().join("copied.txt");
    let copied_capture_arg = copied_capture.to_str().expect("UTF-8 copied capture path");
    let copied = git_flow_in_pty(
        directory.path(),
        &["feature", "start", "terminal-starter", "--no-fetch", "--no-note"],
        &[("PATH", &path), ("CLIPBOARD_CAPTURE", copied_capture_arg)],
        b"",
    );
    let copied_text = combined(&copied);
    assert!(copied.status.success(), "terminal start failed: {copied_text}");
    let copied_stdout = String::from_utf8_lossy(&copied.stdout);
    assert!(copied_stdout.lines().any(|line| line == "Branch: feature/terminal-starter"), "{copied_text}");
    assert!(copied_stdout.contains("Copied starter prompt to clipboard"), "{copied_text}");
    assert_eq!(
        fs::read_to_string(&copied_capture).expect("read captured clipboard text"),
        "Branch: feature/terminal-starter"
    );

    let opt_out_capture = shims.path().join("opt-out.txt");
    let opt_out_capture_arg = opt_out_capture.to_str().expect("UTF-8 opt-out capture path");
    let opted_out = git_flow_in_pty(
        directory.path(),
        &["feature", "start", "terminal-opt-out", "--no-fetch", "--no-note", "--no-clipboard"],
        &[("PATH", &path), ("CLIPBOARD_CAPTURE", opt_out_capture_arg)],
        b"",
    );
    let opted_out_text = combined(&opted_out);
    assert!(opted_out.status.success(), "terminal opt-out start failed: {opted_out_text}");
    assert!(
        String::from_utf8_lossy(&opted_out.stdout).lines().any(|line| line == "Branch: feature/terminal-opt-out"),
        "{opted_out_text}"
    );
    assert!(!opt_out_capture.exists(), "--no-clipboard invoked the clipboard shim");
    assert!(!opted_out_text.contains("Warning: could not copy"), "{opted_out_text}");
}

// Wayland and X11 clipboard tools (wl-copy, xclip) fork a background selection
// owner that inherits stderr and keeps running after the foreground command
// exits. Start must finish as soon as the foreground clipboard tool succeeds,
// rather than blocking on stderr EOF until an unrelated clipboard change kills
// that background owner. The shim reproduces that process shape and keeps the
// background process holding stderr open until the test releases it; exiting
// within the deadline, copying the exact prompt, and printing the confirmation
// establish that start does not wait on it. The release file is always written
// so a failing run neither leaks background processes nor hangs cleanup.
#[test]
fn clipboard_copy_does_not_wait_for_background_selection_owner() {
    use std::time::{Duration, Instant};

    let directory = repository();
    initialize(directory.path());
    let shims = tempfile::tempdir().expect("create clipboard shim directory");
    install_clipboard_shim(
        shims.path(),
        "wl-copy",
        "cat > \"$CLIPBOARD_CAPTURE\"\ncd /\n( while [ ! -f \"$CLIPBOARD_RELEASE\" ]; do sleep 0.05; done ) &\n",
    );
    let path = path_with_prepended(shims.path());
    let capture = shims.path().join("copied.txt");
    let release = shims.path().join("release");
    let capture_arg = capture.to_str().expect("UTF-8 capture path");
    let release_arg = release.to_str().expect("UTF-8 release path");

    let mut child = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "start", "daemon-stderr", "--no-fetch", "--no-note", "--clipboard"])
        .current_dir(directory.path())
        .env("PATH", &path)
        .env("CLIPBOARD_CAPTURE", capture_arg)
        .env("CLIPBOARD_RELEASE", release_arg)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start git-flow with backgrounding clipboard shim");

    let deadline = Instant::now() + Duration::from_secs(5);
    let exited_before_release = loop {
        if child.try_wait().expect("poll git-flow exit").is_some() {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(25));
    };
    fs::write(&release, b"").expect("release background clipboard shim process");

    assert!(exited_before_release, "git-flow start hung waiting on the clipboard tool's background process");
    let started = child.wait_with_output().expect("collect git-flow output");
    let text = combined(&started);
    assert!(started.status.success(), "start failed: {text}");
    assert!(branch_exists(directory.path(), "feature/daemon-stderr"));
    assert!(String::from_utf8_lossy(&started.stdout).contains("Copied starter prompt to clipboard"), "{text}");
    assert_eq!(fs::read_to_string(&capture).expect("read captured clipboard text"), "Branch: feature/daemon-stderr");
}

// Clipboard failures are best-effort: the branch starts successfully, the
// starter prompt remains printed for manual use, and a warning explains the
// missing clipboard update.
#[test]
fn clipboard_failure_warns_without_failing_branch_creation() {
    let directory = repository();
    initialize(directory.path());
    let shims = tempfile::tempdir().expect("create clipboard shim directory");
    for name in ["wl-copy", "xclip", "pbcopy"] {
        install_clipboard_shim(shims.path(), name, "echo clipboard shim failed >&2\nexit 1\n");
    }
    let path = path_with_prepended(shims.path());

    let started = git_flow_with_env(
        directory.path(),
        &["feature", "start", "clipboard-failure", "--no-fetch", "--no-note", "--clipboard"],
        &[("PATH", &path)],
    );
    let text = combined(&started);
    assert!(started.status.success(), "start should survive clipboard failure: {text}");
    assert!(branch_exists(directory.path(), "feature/clipboard-failure"));
    assert!(
        String::from_utf8_lossy(&started.stdout).lines().any(|line| line == "Branch: feature/clipboard-failure"),
        "{text}"
    );
    assert!(
        String::from_utf8_lossy(&started.stderr)
            .contains("Warning: could not copy starter prompt to clipboard: wl-copy: clipboard shim failed"),
        "{text}"
    );
}
