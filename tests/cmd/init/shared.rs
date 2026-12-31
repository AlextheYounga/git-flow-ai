use super::support::{
    branch_exists, config_env, config_value, file_config_value, run_git_flow_with_env,
    seed_global_identity,
};

// Shared init must author a committable .gitflow at the repository root and
// mirror those settings into local config, since existing workflow commands
// read the local Git config. Refs verify the same resolved configuration drives
// branch creation.
#[test]
fn shared_scope_writes_and_activates_shared_configuration() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--defaults", "--init", "--shared"],
        &env,
    );
    assert!(
        output.status.success(),
        "shared init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let shared_file = directory.path().join(".gitflow");
    assert_eq!(
        file_config_value(directory.path(), &shared_file, "gitflow.version"),
        "1.0"
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert!(branch_exists(directory.path(), "main"));
    assert!(branch_exists(directory.path(), "develop"));
}

// A pre-existing .gitflow is protected before `--init` creates a repository:
// without `--force`, merging into that file could silently preserve stale
// configuration that the current defaults do not know about.
#[test]
fn shared_scope_refuses_existing_file_before_creating_repository() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);
    let shared_file = directory.path().join(".gitflow");
    let original = b"[gitflow]\n\tversion = 1.0\n\tprecious = keepme\n";
    std::fs::write(&shared_file, original).expect("seed shared config");

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--defaults", "--init", "--shared"],
        &env,
    );
    assert_eq!(output.status.code(), Some(6));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("already configured via the shared .gitflow file")
    );
    assert_eq!(
        std::fs::read(&shared_file).expect("read shared config"),
        original
    );
    assert!(!directory.path().join(".git").exists());
}

// Force reconfiguration must replace, rather than merge into, a shared file;
// stale keys must also stay out of local config after the new file is copied.
#[test]
fn shared_scope_force_replaces_existing_file() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);
    let shared_file = directory.path().join(".gitflow");
    std::fs::write(
        &shared_file,
        b"[gitflow]\n\tversion = 1.0\n\tprecious = keepme\n",
    )
    .expect("seed shared config");

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--defaults", "--init", "--shared", "--force"],
        &env,
    );
    assert!(
        output.status.success(),
        "forced shared init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        file_config_value(directory.path(), &shared_file, "gitflow.precious"),
        ""
    );
    assert_eq!(
        file_config_value(directory.path(), &shared_file, "gitflow.version"),
        "1.0"
    );
    assert_eq!(config_value(directory.path(), "gitflow.precious"), "");
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert!(branch_exists(directory.path(), "main"));
    assert!(branch_exists(directory.path(), "develop"));
}
