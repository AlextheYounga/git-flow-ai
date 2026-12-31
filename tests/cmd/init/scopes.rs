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
        &["init", "--defaults", "--shared", "--local"],
        &[],
    );
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot use multiple scope options"));
    assert!(stderr.contains("--shared"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}

// Default scope reads effective config but writes locally. A global marker must
// therefore block a second default initialization with a message that identifies
// its source and offers `--local`, rather than silently creating a local copy.
#[test]
fn default_scope_detects_existing_global_configuration() {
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
    let initial =
        run_git_flow_with_env(directory.path(), &["init", "--defaults", "--global"], &env);
    assert!(initial.status.success());

    let repeated = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert_eq!(repeated.status.code(), Some(6));
    let stderr = String::from_utf8_lossy(&repeated.stderr);
    assert!(stderr.contains("global config"));
    assert!(stderr.contains("--local"));
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}

// Explicit global scope must ignore local initialization state. This is the
// reciprocal scope-isolation guarantee: the command can intentionally maintain
// a second configuration layer without rewriting the repository's config.
#[test]
fn global_scope_ignores_existing_local_configuration() {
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
    let local = run_git_flow_with_env(directory.path(), &["init", "--defaults", "--local"], &env);
    assert!(local.status.success());

    let global_init =
        run_git_flow_with_env(directory.path(), &["init", "--defaults", "--global"], &env);
    assert!(
        global_init.status.success(),
        "global init failed: {}",
        String::from_utf8_lossy(&global_init.stderr)
    );
    assert_eq!(
        file_config_value(directory.path(), &global_file, "gitflow.version"),
        "1.0"
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
}

// A relative file path belongs to the invocation directory, even when the
// command runs from a repository subdirectory. The expected file location and
// absence at the work-tree root distinguish invocation-relative from root-
// relative resolution.
#[test]
fn relative_file_scope_resolves_against_invocation_directory() {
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
    let subdirectory = directory.path().join("sub");
    let config_directory = subdirectory.join("cfgdir");
    std::fs::create_dir_all(&config_directory).expect("create invocation config directory");

    let output = run_git_flow_with_env(
        &subdirectory,
        &["init", "--defaults", "--file", "cfgdir/myconfig"],
        &[],
    );
    assert!(
        output.status.success(),
        "relative file init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let config_file = config_directory.join("myconfig");
    assert_eq!(
        file_config_value(directory.path(), &config_file, "gitflow.version"),
        "1.0"
    );
    assert!(!directory.path().join("cfgdir").exists());
}

// System scope is isolated from local config just like global scope, but must
// still use the system config destination selected by the user. The file value
// and absent local marker establish that write boundary.
#[test]
fn system_scope_writes_only_to_system_config() {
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

    let configs = tempfile::tempdir().expect("create isolated config directory");
    let global_file = configs.path().join("global");
    let system_file = configs.path().join("system");
    seed_global_identity(&global_file);
    let global_path = global_file.to_str().expect("UTF-8 test path");
    let system_path = system_file.to_str().expect("UTF-8 test path");
    let env = [
        ("GIT_CONFIG_GLOBAL", global_path),
        ("GIT_CONFIG_SYSTEM", system_path),
    ];

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults", "--system"], &env);
    assert!(
        output.status.success(),
        "system init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        file_config_value(directory.path(), &system_file, "gitflow.version"),
        "1.0"
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}

// A file-scoped destination is validated before Git is asked to create it:
// missing parent directories should be reported without producing a partial
// config file or changing repository-local state.
#[test]
fn file_scope_rejects_a_missing_parent_directory() {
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
        &["init", "--defaults", "--file", "missing/config"],
        &[],
    );
    assert_eq!(output.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("config file directory does not exist")
    );
    assert!(!directory.path().join("missing").exists());
    assert_eq!(config_value(directory.path(), "gitflow.version"), "");
}
