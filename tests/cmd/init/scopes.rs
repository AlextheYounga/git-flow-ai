use super::support::{
    config_env, config_value, file_config_value, run_git, run_git_flow_with_env,
    seed_global_identity,
};

// The upstream scope-isolation scenario protects the distinction between
// effective reads and explicit writes: an existing global setup must not block
// creating repository-local configuration when `--local` is selected.
#[test]
fn local_scope_can_be_initialized_over_existing_global_scope() {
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

    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let global_init =
        run_git_flow_with_env(directory.path(), &["init", "--defaults", "--global"], &env);
    assert!(
        global_init.status.success(),
        "global init failed: {}",
        String::from_utf8_lossy(&global_init.stderr)
    );
    let global_version =
        super::support::file_config_value(directory.path(), &global_file, "gitflow.version");
    assert_eq!(global_version, "1.0");
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");

    let local_init =
        run_git_flow_with_env(directory.path(), &["init", "--defaults", "--local"], &env);
    assert!(
        local_init.status.success(),
        "local init failed: {}",
        String::from_utf8_lossy(&local_init.stderr)
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
}

// File scope is a separate configuration destination: an explicit `--file`
// must not leak the marker into repository-local config, where later commands
// would mistake the repository for locally initialized.
#[test]
fn file_scope_writes_configuration_only_to_the_requested_file() {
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

    let config_directory = tempfile::tempdir().expect("create config directory");
    let config_file = config_directory.path().join("gitflow-config");
    let output = run_git_flow_with_env(
        directory.path(),
        &[
            "init",
            "--defaults",
            "--file",
            config_file.to_str().expect("UTF-8 test path"),
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "file-scoped init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        file_config_value(directory.path(), &config_file, "gitflow.version"),
        "1.0"
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}

// Scope selection is validated before any config is written, because choosing
// two destinations has no unambiguous meaning and partial writes would leave
// the repository appearing initialized in only one of them.
#[test]
fn rejects_mutually_exclusive_scopes_without_writing_configuration() {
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

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--defaults", "--local", "--global"],
        &[],
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot use multiple scope options"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}
