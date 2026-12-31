use super::support::{
    branch_exists, config_env, config_value, file_config_exists, file_config_value, run_git,
    run_git_flow, run_git_flow_with_env, seed_config, seed_global_identity,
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
    for base in ["main", "develop"] {
        assert!(
            !file_config_exists(
                directory.path(),
                &shared_file,
                &format!("gitflow.branch.{base}.worktree")
            ),
            "shared config must omit worktree defaults for base branch {base}"
        );
    }
    for topic in ["feature", "fix", "refactor", "release", "hotfix", "support"] {
        assert_eq!(
            file_config_value(
                directory.path(),
                &shared_file,
                &format!("gitflow.branch.{topic}.worktree")
            ),
            "false",
            "shared config must explicitly disable worktrees for topic {topic}"
        );
    }
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert!(branch_exists(directory.path(), "main"));
    assert!(branch_exists(directory.path(), "develop"));
}

// Shared config is repository-owned even when init runs below the work-tree
// root. Checking both paths prevents different developers from committing
// different `.gitflow` files based on their current directory.
#[test]
fn shared_scope_writes_at_repository_root_from_subdirectory() {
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
    std::fs::create_dir(&subdirectory).expect("create subdirectory");

    let output = run_git_flow_with_env(&subdirectory, &["init", "--shared", "--defaults"], &[]);
    assert!(
        output.status.success(),
        "shared init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(directory.path().join(".gitflow").is_file());
    assert!(!subdirectory.join(".gitflow").exists());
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
    let shared_file = directory.path().join(".gitflow");
    let initial = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(
        initial.status.success(),
        "initial shared init failed: {}",
        String::from_utf8_lossy(&initial.stderr)
    );
    seed_config(&shared_file, "gitflow.branch.feature.prefix", "sentinel/");
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.branch.oldtype.type", "topic"],
    );

    let output = run_git_flow(
        directory.path(),
        &["init", "--defaults", "--shared", "--force"],
    );
    assert!(
        output.status.success(),
        "forced shared init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        file_config_value(
            directory.path(),
            &shared_file,
            "gitflow.branch.feature.prefix"
        ),
        "feature/"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "feature/"
    );
    assert_eq!(config_value(directory.path(), "gitflow.version"), "1.0");
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.oldtype.type"),
        ""
    );
    assert!(branch_exists(directory.path(), "main"));
    assert!(branch_exists(directory.path(), "develop"));
}
