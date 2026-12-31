use std::{
    ffi::OsString,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

use tempfile::TempDir;

use super::support::{git, git_flow, initialize, repository};

fn failing_git_shim(expected_arguments: &str) -> (TempDir, OsString) {
    let shim_directory = tempfile::tempdir().expect("create git shim directory");
    let real_git = std::env::split_paths(&std::env::var_os("PATH").expect("PATH is set"))
        .map(|directory| directory.join("git"))
        .find(|candidate| candidate.is_file())
        .expect("find the real git executable");
    let real_git = shell_quote(&real_git);
    let script = format!(
        "#!/bin/sh\nif [ \"$*\" = '{expected_arguments}' ]; then\n  echo 'fatal: simulated git failure' >&2\n  exit 128\nfi\nexec {real_git} \"$@\"\n"
    );
    let shim_path = shim_directory.path().join("git");
    std::fs::write(&shim_path, script).expect("write git shim");
    let mut permissions = std::fs::metadata(&shim_path)
        .expect("read git shim permissions")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&shim_path, permissions).expect("make git shim executable");

    let mut search_path = vec![shim_directory.path().to_path_buf()];
    search_path.extend(std::env::split_paths(
        &std::env::var_os("PATH").expect("PATH is set"),
    ));
    (
        shim_directory,
        std::env::join_paths(search_path).expect("build shim search path"),
    )
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

fn run_with_git_path(directory: &Path, args: &[&str], path: &OsString) -> Output {
    Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(args)
        .current_dir(directory)
        .env("PATH", path)
        .output()
        .expect("run git-flow through the controlled git shim")
}

// If Git cannot enumerate worktrees, the topic listing must fail rather than
// presenting a dash that falsely claims none of the branches has a checkout.
#[test]
fn topic_list_aborts_when_git_worktree_listing_fails() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let (_shim, path) = failing_git_shim("worktree list --porcelain");

    let listing = run_with_git_path(directory.path(), &["feature", "list", "--worktrees"], &path);
    assert_eq!(listing.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&listing.stderr).starts_with("Error:"));
    assert!(String::from_utf8_lossy(&listing.stderr).contains("simulated git failure"));
    assert!(!String::from_utf8_lossy(&listing.stdout).contains("example"));
}

// Both user-facing listings must fail closed when the bulk provenance read
// fails; treating unknown ownership as unmanaged could misstate cleanup safety.
#[test]
fn worktree_listings_abort_when_provenance_cannot_be_read() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/example",
            "--path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(added.status.success());

    let (_shim, path) =
        failing_git_shim(r"config --local --null --get-regexp ^gitflow\.worktree\..*\.managed$");
    for args in [
        &["worktree", "list"][..],
        &["feature", "list", "--worktrees"][..],
    ] {
        let listing = run_with_git_path(directory.path(), args, &path);
        assert_eq!(
            listing.status.code(),
            Some(3),
            "{args:?}: {}",
            String::from_utf8_lossy(&listing.stderr)
        );
        assert!(String::from_utf8_lossy(&listing.stderr).starts_with("Error:"));
        assert!(
            !String::from_utf8_lossy(&listing.stdout).contains("(unmanaged)"),
            "{args:?}: {}",
            String::from_utf8_lossy(&listing.stdout)
        );
    }
}

// Bulk worktree and provenance reads keep list cost independent of the number
// of rows; Git trace verifies those reads are not repeated once per branch.
#[test]
fn worktree_list_uses_bulk_reads() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    for index in 1..=5 {
        let branch = format!("feature/b{index:02}");
        git(directory.path(), &["branch", &branch, "develop"]);
        let destination = worktree_root.path().join(&branch);
        let added = git_flow(
            directory.path(),
            &[
                "worktree",
                "add",
                &branch,
                "--path",
                destination.to_str().expect("UTF-8 worktree path"),
                "--quiet",
                "--no-cd",
            ],
        );
        assert!(
            added.status.success(),
            "worktree add failed: {}",
            String::from_utf8_lossy(&added.stderr)
        );
    }
    git(directory.path(), &["branch", "feature/by-hand", "develop"]);
    let handmade = worktree_root.path().join("feature/by-hand");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            handmade.to_str().expect("UTF-8 hand-made worktree path"),
            "feature/by-hand",
        ],
    );
    let trace_path = worktree_root.path().join("git-trace.log");

    let listing = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "list"])
        .current_dir(directory.path())
        .env("GIT_TRACE", &trace_path)
        .output()
        .expect("list worktrees with Git tracing enabled");
    assert!(
        listing.status.success(),
        "worktree list failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let output = String::from_utf8_lossy(&listing.stdout);
    assert_eq!(output.lines().count(), 6, "{output}");
    assert_eq!(output.matches("(unmanaged)").count(), 1, "{output}");

    let trace = std::fs::read_to_string(trace_path).expect("read Git trace");
    let worktree_reads = trace
        .lines()
        .filter(|line| line.contains("git worktree list --porcelain"))
        .count();
    let marker_reads = trace
        .lines()
        .filter(|line| line.contains("get-regexp '^gitflow\\.worktree\\..*\\.managed$'"))
        .count();
    let per_branch_marker_reads = trace
        .lines()
        .filter(|line| line.contains("git config --local --get gitflow.worktree."))
        .count();
    assert_eq!(worktree_reads, 1, "{trace}");
    assert_eq!(marker_reads, 1, "{trace}");
    assert_eq!(per_branch_marker_reads, 0, "{trace}");
}
