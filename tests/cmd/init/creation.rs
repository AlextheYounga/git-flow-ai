use super::support::{
    branch_exists, config_env, config_value, run_git_flow_with_env, seed_config,
    seed_global_identity,
};

// The upstream --init case resolves the selected trunk before invoking Git.
// Setting an ambient init.defaultBranch to another name and suppressing branch
// creation makes HEAD itself evidence that git-flow's resolved trunk won.
#[test]
fn creates_repository_with_the_resolved_custom_trunk() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    seed_config(&global_file, "init.defaultBranch", "legacy");
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--init", "--main", "trunk", "--no-create-branches"],
        &env,
    );
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let head = super::support::run_git(directory.path(), &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "trunk");
    assert!(!branch_exists(directory.path(), "legacy"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.trunk.type"),
        "base"
    );
}

// An invalid trunk must be rejected before `git init`: Git leaves a repository
// behind even when its initial-branch option fails, so the absence of `.git`
// protects the user's directory from a partially created repository.
#[test]
fn rejects_invalid_trunk_before_creating_repository() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &[
            "init",
            "--init",
            "--main",
            "bad name",
            "--no-create-branches",
        ],
        &env,
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "expected invalid-input exit code, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid branch name: bad name"));
    assert!(!directory.path().join(".git").exists());
    assert_eq!(
        std::fs::read_dir(directory.path())
            .expect("read invocation directory")
            .count(),
        0
    );
}

// The upstream outside-repository failure case preserves the opt-in creation
// contract. With non-interactive stdin and no `--init`, the command must fail
// without creating files, even when Git identity is configured.
#[test]
fn outside_repository_requires_init_opt_in() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert_eq!(
        output.status.code(),
        Some(3),
        "expected Git-error exit code, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("not a git repository. Please run 'git init' first")
    );
    assert!(!directory.path().join(".git").exists());
    assert_eq!(
        std::fs::read_dir(directory.path())
            .expect("read invocation directory")
            .count(),
        0
    );
}
