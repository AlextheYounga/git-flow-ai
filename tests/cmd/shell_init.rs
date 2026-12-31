use std::process::{Command, Stdio};

use super::support::{git_flow, repository};

// Each generated wrapper must route `git flow` and `git-flow` through the
// navigation channel without capturing command output or leaking its env var.
#[test]
fn prints_navigation_wrappers_for_supported_shells() {
    let directory = repository();
    for shell in ["bash", "zsh", "fish"] {
        let generated = git_flow(directory.path(), &["shell-init", shell]);
        assert!(
            generated.status.success(),
            "shell-init {shell} failed: {}",
            String::from_utf8_lossy(&generated.stderr)
        );
        assert!(generated.stderr.is_empty());
        let script = String::from_utf8_lossy(&generated.stdout);
        for required in ["GIT_FLOW_CD_FILE=", "mktemp", "rm -f"] {
            assert!(
                script.contains(required),
                "{shell} wrapper is missing {required:?}"
            );
        }
        assert!(
            !script.contains("export GIT_FLOW_CD_FILE"),
            "{shell} wrapper must scope the navigation variable to one command"
        );
        match shell {
            "fish" => {
                assert!(script.contains("function git-flow"));
                assert!(script.contains("function git"));
                assert!(script.contains("command git $argv"));
                assert!(script.contains("env GIT_FLOW_CD_FILE="));
            }
            _ => {
                assert!(script.contains("git-flow()"));
                assert!(script.contains("git()"));
                assert!(script.contains(r#"command git "$@""#));
                assert!(script.contains(r#"command git-flow "$@""#));
            }
        }
    }
}

// Bash must parse its emitted script, and sourcing it in POSIX mode must still
// install the git wrapper without defining the unsupported git-flow function.
#[test]
fn bash_script_parses_and_sources_in_posix_mode() {
    let directory = repository();
    let generated = git_flow(directory.path(), &["shell-init", "bash"]);
    assert!(generated.status.success());

    let mut syntax = Command::new("bash")
        .args(["-n"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start bash syntax check");
    std::io::Write::write_all(
        syntax.stdin.as_mut().expect("open bash stdin"),
        &generated.stdout,
    )
    .expect("send generated script to bash");
    drop(syntax.stdin.take());
    let syntax = syntax
        .wait_with_output()
        .expect("wait for bash syntax check");
    assert!(
        syntax.status.success(),
        "bash rejected generated script: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let script = String::from_utf8_lossy(&generated.stdout);
    let sourced = Command::new("bash")
        .args([
            "--posix",
            "-c",
            &format!("{script}\nprintf 'SOURCED\\n'; type -t git"),
        ])
        .output()
        .expect("source generated script in POSIX mode");
    assert!(
        sourced.status.success(),
        "bash did not survive POSIX-mode source: {}",
        String::from_utf8_lossy(&sourced.stderr)
    );
    let output = String::from_utf8_lossy(&sourced.stdout);
    assert!(output.contains("SOURCED"));
    assert!(output.contains("function"));
}

// The emitted Bash wrapper must pass the private navigation channel through a
// real CLI invocation, preserve command output/status, move the interactive
// shell, and remove its per-command temporary file.
#[test]
fn bash_wrapper_navigates_without_leaking_a_destination_to_later_commands() {
    let directory = repository();
    super::support::initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    super::support::git(directory.path(), &["branch", "feature/example", "develop"]);
    super::support::git(
        directory.path(),
        &[
            "worktree",
            "add",
            destination.to_str().expect("UTF-8 worktree path"),
            "feature/example",
        ],
    );
    let generated = git_flow(directory.path(), &["shell-init", "bash"]);
    assert!(generated.status.success());
    let binary_directory = std::path::Path::new(env!("CARGO_BIN_EXE_git-flow"))
        .parent()
        .expect("git-flow binary directory");
    let path = std::env::join_paths(std::iter::once(binary_directory.to_owned()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("join executable search paths");
    let temp_directory = tempfile::tempdir().expect("create wrapper temp directory");
    let script = format!(
        "{}\ngit flow feature checkout example\ngit flow feature list\npwd -P\n",
        String::from_utf8_lossy(&generated.stdout)
    );

    let wrapped = Command::new("bash")
        .args(["--noprofile", "--norc", "-c", &script])
        .current_dir(directory.path())
        .env("PATH", path)
        .env("TMPDIR", temp_directory.path())
        .output()
        .expect("run Bash navigation wrapper");
    assert!(
        wrapped.status.success(),
        "wrapper failed: stdout={} stderr={}",
        String::from_utf8_lossy(&wrapped.stdout),
        String::from_utf8_lossy(&wrapped.stderr)
    );
    let stdout = String::from_utf8_lossy(&wrapped.stdout);
    let lines = stdout.lines().collect::<Vec<_>>();
    assert_eq!(
        lines.last().copied(),
        Some(destination.to_str().expect("UTF-8 worktree path"))
    );
    assert!(stdout.contains("Worktree for branch 'feature/example'"));
    assert!(stdout.contains("Feature branches:"));
    assert!(!stdout.contains("Tip:"));
    assert_eq!(
        std::fs::read_dir(temp_directory.path())
            .expect("read wrapper temp directory")
            .count(),
        0
    );
}

// An unsupported shell is rejected rather than silently printing an empty
// integration script that looks like a successful setup.
#[test]
fn rejects_an_unsupported_shell() {
    let directory = repository();
    let generated = git_flow(directory.path(), &["shell-init", "tcsh"]);
    assert_eq!(generated.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&generated.stderr)
            .contains("invalid argument \"tcsh\" for \"git-flow shell-init\"")
    );
    assert!(generated.stdout.is_empty());
}

// shell-init requires exactly one shell name; the command reports its
// argument contract and usage through the same command-error exit code as
// unsupported names instead of exposing clap's unrelated parser status.
#[test]
fn requires_a_shell_argument() {
    let directory = repository();
    let generated = git_flow(directory.path(), &["shell-init"]);
    assert_eq!(generated.status.code(), Some(1));
    let error = String::from_utf8_lossy(&generated.stderr);
    assert!(error.contains("accepts 1 arg(s), received 0"));
    assert!(error.contains("Usage:"));
    assert!(error.contains("shell-init"));
    assert!(generated.stdout.is_empty());
}
