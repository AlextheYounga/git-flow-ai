use std::{
    env, fs,
    path::{Path, PathBuf},
};

use super::{
    hooks_support::{git_attempt, head, install_existing_hook, make_executable, ok, run_hook, run_program, text},
    support::{git, git_flow, git_with_env, repository},
};

fn initialize_from_copy(repo: &Path, hook_name: &str, hook_script: &str) -> (tempfile::TempDir, PathBuf) {
    let installation = tempfile::tempdir().expect("create installation");
    let executable = installation.path().join("git-flow");
    fs::copy(env!("CARGO_BIN_EXE_git-flow"), &executable).expect("copy git-flow executable");
    make_executable(&executable);
    install_existing_hook(repo, hook_name, hook_script);
    let data_home = tempfile::tempdir().expect("create init data home");
    let initialized = run_program(
        &executable,
        repo,
        &["init", "--defaults", "--no-skills"],
        &[("XDG_DATA_HOME", data_home.path().to_str().expect("UTF-8 data home"))],
    );
    assert!(initialized.status.success(), "init failed: {}", text(&initialized));
    (installation, executable)
}

fn disable_rust(repo: &Path, executable: &Path, hook_name: &str, mode: &str) {
    match mode {
        "record" => {
            fs::remove_file(repo.join(format!(".git/hooks/{hook_name}.git-flow-executable")))
                .expect("remove executable record");
        }
        "executable" => {
            fs::remove_file(executable).expect("remove recorded executable");
        }
        _ => panic!("unknown disable mode: {mode}"),
    }
}

fn install_decoy_git_flow() -> (tempfile::TempDir, PathBuf, String) {
    let directory = tempfile::tempdir().expect("create decoy directory");
    let marker = directory.path().join("decoy-ran");
    let decoy = directory.path().join("git-flow");
    fs::write(&decoy, "#!/bin/sh\nprintf 'decoy-ran\\n' > \"$DECOY_MARKER\"\nexit 99\n").expect("write decoy git-flow");
    make_executable(&decoy);
    let path = format!(
        "{}:{}",
        directory.path().to_str().expect("UTF-8 decoy directory"),
        env::var("PATH").unwrap_or_default()
    );
    (directory, marker, path)
}

// When the sibling executable record or recorded binary is unavailable (for
// example after an upgrade or uninstall), commit-msg must still preserve and
// run the user's original hook, fail open after it succeeds, and never fall
// back to a different git-flow binary from PATH.
#[test]
fn commit_msg_fallback_runs_original_when_rust_is_unavailable() {
    for mode in ["record", "executable"] {
        let directory = repository();
        let repo = directory.path();
        let (installation, executable) = initialize_from_copy(
            repo,
            "commit-msg",
            "#!/bin/sh\n\
             printf 'fallback-original-out\\n'\n\
             printf 'fallback-original-err\\n' >&2\n\
             printf 'Fallback-Original: ran\\n' >> \"$1\"\n",
        );
        disable_rust(repo, &executable, "commit-msg", mode);
        let (_decoy_directory, decoy_marker, path) = install_decoy_git_flow();
        let data_home = tempfile::tempdir().expect("create data home");
        let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
        let message = format!("feat: fallback with {mode} unavailable");
        fs::write(repo.join("change.txt"), "change\n").expect("write commit change");
        ok(&git(repo, &["add", "change.txt"]));
        let committed = git_with_env(
            repo,
            &["commit", "-m", &message],
            &[
                ("PATH", path.as_str()),
                ("DECOY_MARKER", decoy_marker.to_str().expect("UTF-8 decoy marker")),
                ("XDG_DATA_HOME", data_home_path),
            ],
        );
        let output = text(&committed);
        assert!(committed.status.success(), "{mode}: commit should fail open after original hook: {output}");
        assert!(output.contains("fallback-original-out"), "{mode}: original stdout missing: {output}");
        assert!(output.contains("fallback-original-err"), "{mode}: original stderr missing: {output}");
        let committed_message = String::from_utf8_lossy(&git(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
        assert!(
            committed_message.contains("Fallback-Original: ran"),
            "{mode}: original hook message edit missing: {committed_message}"
        );
        assert!(!decoy_marker.exists(), "{mode}: fallback must not invoke git-flow from PATH");
        drop(installation);
    }
}

// A failing preserved commit-msg hook must retain its exact output and exit
// status when Rust dispatch is unavailable, and must block the commit instead
// of being skipped by the failed launcher.
#[test]
fn commit_msg_fallback_preserves_original_failure_when_rust_is_unavailable() {
    for mode in ["record", "executable"] {
        let directory = repository();
        let repo = directory.path();
        let (installation, executable) = initialize_from_copy(
            repo,
            "commit-msg",
            "#!/bin/sh\n\
             printf 'fallback-blocked-out\\n'\n\
             printf 'fallback-blocked-err\\n' >&2\n\
             exit 6\n",
        );
        disable_rust(repo, &executable, "commit-msg", mode);
        let data_home = tempfile::tempdir().expect("create data home");
        let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
        let before = head(repo);
        fs::write(repo.join("change.txt"), "change\n").expect("write commit change");
        ok(&git(repo, &["add", "change.txt"]));
        let committed =
            git_attempt(repo, &["commit", "-m", "feat: blocked fallback"], &[("XDG_DATA_HOME", data_home_path)]);
        let output = text(&committed);
        assert!(!committed.status.success(), "{mode}: original failure must block commit: {output}");
        assert!(output.contains("fallback-blocked-out"), "{mode}: original stdout missing: {output}");
        assert!(output.contains("fallback-blocked-err"), "{mode}: original stderr missing: {output}");
        assert_eq!(head(repo), before, "{mode}: blocked commit must not move HEAD");

        let direct = run_hook(&repo.join(".git/hooks/commit-msg"), repo, &["ignored"], None, &[]);
        assert_eq!(direct.status.code(), Some(6), "{mode}: exact hook status changed: {}", text(&direct));
        assert!(text(&direct).contains("fallback-blocked-out"));
        assert!(text(&direct).contains("fallback-blocked-err"));
        drop(installation);
    }
}

// When Rust dispatch is unavailable, pre-push must still buffer stdin, run the
// preserved original hook with its arguments and output, and only then fail the
// mandatory guard; if the original fails, its exact status must win instead.
#[test]
fn pre_push_fallback_runs_original_with_stdin_before_guard_failure() {
    for mode in ["record", "executable"] {
        let directory = repository();
        let repo = directory.path();
        let (installation, executable) = initialize_from_copy(
            repo,
            "pre-push",
            "#!/bin/sh\n\
             printf 'fallback-pre-push-out\\n'\n\
             printf 'fallback-pre-push-err\\n' >&2\n\
             printf '%s\\n' \"$@\" > \"$(git rev-parse --show-toplevel)/fallback-pre-push-args\"\n\
             cat > \"$(git rev-parse --show-toplevel)/fallback-pre-push-stdin\"\n\
             exit 0\n",
        );
        disable_rust(repo, &executable, "pre-push", mode);
        let (_decoy_directory, decoy_marker, path) = install_decoy_git_flow();
        let fallback_temp = tempfile::tempdir().expect("create fallback temp directory");
        let fallback_temp_path = fallback_temp.path().to_str().expect("UTF-8 fallback temp directory");
        let input = b"refs/heads/main 1111111111111111111111111111111111111111 refs/heads/main 2222222222222222222222222222222222222222\n";
        let hook = repo.join(".git/hooks/pre-push");
        let output = run_hook(
            &hook,
            repo,
            &["origin", "remote-url"],
            Some(input),
            &[
                ("PATH", path.as_str()),
                ("DECOY_MARKER", decoy_marker.to_str().expect("UTF-8 decoy marker")),
                ("TMPDIR", fallback_temp_path),
            ],
        );
        let output_text = text(&output);
        assert_eq!(output.status.code(), Some(127), "{mode}: missing guard must block push: {output_text}");
        assert!(output_text.contains("fallback-pre-push-out"), "{mode}: original stdout missing: {output_text}");
        assert!(output_text.contains("fallback-pre-push-err"), "{mode}: original stderr missing: {output_text}");
        let args = fs::read_to_string(repo.join("fallback-pre-push-args")).expect("read fallback args");
        assert_eq!(args.lines().collect::<Vec<_>>(), vec!["origin", "remote-url"], "{mode}: arguments changed");
        let received = fs::read_to_string(repo.join("fallback-pre-push-stdin")).expect("read fallback stdin");
        assert_eq!(received.as_bytes(), input, "{mode}: stdin changed");
        assert!(!decoy_marker.exists(), "{mode}: fallback must not invoke git-flow from PATH");
        assert_eq!(
            fs::read_dir(fallback_temp.path()).expect("read fallback temp directory").count(),
            0,
            "{mode}: fallback pre-push input must be cleaned up"
        );

        fs::write(
            repo.join(".git/hooks/pre-push.pre-git-flow"),
            "#!/bin/sh\nprintf 'fallback-pre-push-blocked\\n'\nexit 7\n",
        )
        .expect("replace preserved hook with failing hook");
        let blocked = run_hook(
            &hook,
            repo,
            &["origin", "remote-url"],
            Some(b"refs/notes/messages/local a refs/notes/messages/local b\n"),
            &[("TMPDIR", fallback_temp_path)],
        );
        let blocked_text = text(&blocked);
        assert_eq!(blocked.status.code(), Some(7), "{mode}: original failure status lost: {blocked_text}");
        assert!(blocked_text.contains("fallback-pre-push-blocked"), "{mode}: missing original output: {blocked_text}");
        assert!(
            !blocked_text.contains("refusing to push local coordination messages ref"),
            "{mode}: guard must not run after original failure: {blocked_text}"
        );
        assert_eq!(
            fs::read_dir(fallback_temp.path()).expect("read fallback temp directory").count(),
            0,
            "{mode}: failed original pre-push hook must still clean up temp input"
        );
        drop(installation);
    }
}

// Pre-push stdin must not depend on a predictable file in the shared temp
// directory, so a missing or hostile TMPDIR cannot break it or expose a
// truncation target; a guard failure still returns the dispatcher's error code.
#[cfg(unix)]
#[test]
fn pre_push_does_not_require_or_create_shared_temp_files() {
    let directory = repository();
    let repo = directory.path();
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    let hook = repo.join(".git/hooks/pre-push");
    let temp_parent = tempfile::tempdir().expect("create temp parent");
    let missing = temp_parent.path().join("missing-tmpdir");
    let missing_path = missing.to_str().expect("UTF-8 missing temp directory");
    let allowed = run_hook(
        &hook,
        repo,
        &["origin", "url"],
        Some(b"refs/heads/main a refs/heads/main b\n"),
        &[("TMPDIR", missing_path)],
    );
    assert!(allowed.status.success(), "pre-push must not need a temp directory: {}", text(&allowed));
    assert!(!missing.exists(), "pre-push must not create temp storage under TMPDIR");

    let blocked = run_hook(
        &hook,
        repo,
        &["origin", "url"],
        Some(b"refs/notes/messages/local a refs/notes/messages/local b\n"),
        &[("TMPDIR", missing_path)],
    );
    let blocked_text = text(&blocked);
    assert_eq!(blocked.status.code(), Some(3), "guard failure status changed: {blocked_text}");
    assert!(blocked_text.contains("refusing to push local coordination messages ref"), "{blocked_text}");
    assert!(!missing.exists(), "pre-push must not create temp storage on guard errors");
}

// A first installation must refuse to touch either an unrelated executable
// record or the user's existing hook; init keeps its existing warning behavior,
// and nothing is moved to a backup or truncated.
#[test]
fn install_refuses_unmanaged_executable_record_without_modifying_existing_hook() {
    let directory = repository();
    let repo = directory.path();
    let original = "#!/bin/sh\nprintf 'user-original\\n' > \"$(git rev-parse --show-toplevel)/user-ran\"\n";
    install_existing_hook(repo, "commit-msg", original);
    let record = repo.join(".git/hooks/commit-msg.git-flow-executable");
    fs::write(&record, "user-owned sidecar data\n").expect("write unmanaged executable record");
    let initialized = git_flow(repo, &["init", "--defaults", "--no-skills"]);
    let output = text(&initialized);
    assert!(initialized.status.success(), "init warning must not fail initialization: {output}");
    assert!(output.contains("Warning: Git hooks were not installed:"), "missing init warning: {output}");
    assert_eq!(fs::read_to_string(repo.join(".git/hooks/commit-msg")).expect("read original hook"), original);
    assert_eq!(fs::read_to_string(&record).expect("read unmanaged record"), "user-owned sidecar data\n");
    assert!(!repo.join(".git/hooks/commit-msg.pre-git-flow").exists(), "original hook must not be moved");
}

// A pre-existing symlink at the executable record path must also be refused
// without following it and truncating its target.
#[cfg(unix)]
#[test]
fn install_refuses_symlink_executable_record_without_truncating_target() {
    use std::os::unix::fs::symlink;

    let directory = repository();
    let repo = directory.path();
    let original = "#!/bin/sh\nexit 0\n";
    install_existing_hook(repo, "commit-msg", original);
    let target = directory.path().join("user-record-target");
    fs::write(&target, "user target data\n").expect("write symlink target");
    let record = repo.join(".git/hooks/commit-msg.git-flow-executable");
    symlink(&target, &record).expect("create executable record symlink");
    let initialized = git_flow(repo, &["init", "--defaults", "--no-skills"]);
    let output = text(&initialized);
    assert!(initialized.status.success(), "init warning must not fail initialization: {output}");
    assert!(output.contains("Warning: Git hooks were not installed:"), "missing init warning: {output}");
    assert_eq!(fs::read_to_string(&target).expect("read symlink target"), "user target data\n");
    assert!(
        fs::symlink_metadata(&record).expect("inspect record symlink").file_type().is_symlink(),
        "symlink record must remain untouched"
    );
    assert_eq!(fs::read_to_string(repo.join(".git/hooks/commit-msg")).expect("read original hook"), original);
    assert!(!repo.join(".git/hooks/commit-msg.pre-git-flow").exists(), "original hook must not be moved");
}

// Shells execute an executable hook text file without a shebang through their
// script fallback (ENOEXEC). The Rust chain must preserve that fallback with
// stdin for pre-push as well as for ordinary hook arguments.
#[test]
fn pre_push_hook_runs_existing_script_without_shebang_with_stdin() {
    let directory = repository();
    let repo = directory.path();
    install_existing_hook(repo, "pre-push", "cat > \"$(git rev-parse --show-toplevel)/noshebang-pre-push-stdin\"\n");
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    let input = b"refs/heads/main a refs/heads/main b\n";
    let output = run_hook(&repo.join(".git/hooks/pre-push"), repo, &["origin", "remote-url"], Some(input), &[]);
    assert!(output.status.success(), "no-shebang pre-push hook failed: {}", text(&output));
    let received = fs::read(repo.join("noshebang-pre-push-stdin")).expect("read no-shebang pre-push stdin");
    assert_eq!(received, input);
}

// The coordination installer shares the same ownership rule: an existing hook
// and an unrelated executable record must both stay untouched instead of being
// moved, overwritten, or truncated.
#[test]
fn coordination_install_refuses_unmanaged_executable_record_without_modifying_pre_commit() {
    let directory = repository();
    let repo = directory.path();
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    let original = "#!/bin/sh\nprintf 'user-pre-commit\\n'\n";
    install_existing_hook(repo, "pre-commit", original);
    let record = repo.join(".git/hooks/pre-commit.git-flow-executable");
    fs::write(&record, "user-owned pre-commit sidecar\n").expect("write unmanaged pre-commit record");
    let installed = git_flow(repo, &["agents", "hook", "install"]);
    let output = text(&installed);
    assert!(!installed.status.success(), "coordination install must refuse an unmanaged record: {output}");
    assert!(output.contains("cannot install pre-commit hook"), "missing ownership error: {output}");
    assert_eq!(fs::read_to_string(repo.join(".git/hooks/pre-commit")).expect("read pre-commit"), original);
    assert_eq!(fs::read_to_string(&record).expect("read pre-commit record"), "user-owned pre-commit sidecar\n");
    assert!(!repo.join(".git/hooks/pre-commit.pre-git-flow-coordination").exists());
}

// Shells execute an executable hook text file without a shebang through their
// script fallback (ENOEXEC). Preserve that behavior for direct exec from Rust,
// including the hook's message edits, output, and exact failure status.
#[test]
fn commit_msg_hook_runs_existing_script_without_shebang() {
    let directory = repository();
    let repo = directory.path();
    install_existing_hook(
        repo,
        "commit-msg",
        "printf 'noshebang-hook-out\\n'\nprintf 'No-Shebang: ran\\n' >> \"$1\"\n",
    );
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    let data_home = tempfile::tempdir().expect("create data home");
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    fs::write(repo.join("first.txt"), "first\n").expect("write first change");
    ok(&git(repo, &["add", "first.txt"]));
    let committed = git_with_env(repo, &["commit", "-m", "feat: no shebang"], &[("XDG_DATA_HOME", data_home_path)]);
    let output = text(&committed);
    assert!(committed.status.success(), "no-shebang hook must run: {output}");
    assert!(output.contains("noshebang-hook-out"), "missing hook output: {output}");
    let message = String::from_utf8_lossy(&git(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(message.contains("No-Shebang: ran"), "missing hook message edit: {message}");

    fs::write(repo.join(".git/hooks/commit-msg.pre-git-flow"), "printf 'noshebang-blocked\\n'\nexit 5\n")
        .expect("replace preserved hook with failing no-shebang hook");
    let before = head(repo);
    fs::write(repo.join("second.txt"), "second\n").expect("write second change");
    ok(&git(repo, &["add", "second.txt"]));
    let blocked =
        git_attempt(repo, &["commit", "-m", "feat: blocked no shebang"], &[("XDG_DATA_HOME", data_home_path)]);
    let blocked_output = text(&blocked);
    assert!(!blocked.status.success(), "failing no-shebang hook must block commit: {blocked_output}");
    assert!(blocked_output.contains("noshebang-blocked"), "missing failure output: {blocked_output}");
    assert_eq!(head(repo), before, "blocked commit must not move HEAD");
    let direct = run_hook(&repo.join(".git/hooks/commit-msg"), repo, &["ignored"], None, &[]);
    assert_eq!(direct.status.code(), Some(5), "no-shebang hook status changed: {}", text(&direct));
    assert!(text(&direct).contains("noshebang-blocked"));
}
