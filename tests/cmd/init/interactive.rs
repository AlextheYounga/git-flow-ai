use super::support::{
    branch_exists, config_env, config_value, run_git, run_git_flow, run_git_flow_with_input_env,
    seed_global_identity,
};

fn committed_repository() -> tempfile::TempDir {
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
    directory
}

// The upstream interactive case verifies that answers are applied to both
// branch names and topic prefixes, and that the configured base refs are
// created. Running through stdin exercises the real CLI prompt sequence.
#[test]
fn interactive_answers_configure_names_and_create_base_branches() {
    let directory = committed_repository();
    let input = "custom-main\ncustom-dev\nf/\nb/\nrf/\nr/\nh/\ns/\n\n";

    let output = run_git_flow_with_input_env(directory.path(), &["init"], input, &[]);
    assert!(
        output.status.success(),
        "interactive init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Branch name for production releases"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.custom-main.type"),
        "base"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.custom-dev.parent"),
        "custom-main"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        "f/"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.fix.prefix"),
        "b/"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.refactor.prefix"),
        "rf/"
    );
    assert!(branch_exists(directory.path(), "custom-main"));
    assert!(branch_exists(directory.path(), "custom-dev"));
}

// Pressing Enter at the tag-prefix prompt must preserve the upstream empty
// default; release and hotfix tags should not acquire an invented prefix.
#[test]
fn interactive_empty_tag_prefix_stays_empty() {
    let directory = committed_repository();
    let output =
        run_git_flow_with_input_env(directory.path(), &["init"], "\n\n\n\n\n\n\n\n\n", &[]);
    assert!(
        output.status.success(),
        "interactive init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.release.tagprefix"),
        ""
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.hotfix.tagprefix"),
        ""
    );
}

// An explicit interactive tag prefix applies to both tagged branch types,
// which keeps release and hotfix naming consistent.
#[test]
fn interactive_tag_prefix_applies_to_release_and_hotfix() {
    let directory = committed_repository();
    let output =
        run_git_flow_with_input_env(directory.path(), &["init"], "\n\n\n\n\n\n\n\nv\n", &[]);
    assert!(
        output.status.success(),
        "interactive init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.release.tagprefix"),
        "v"
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.hotfix.tagprefix"),
        "v"
    );
}

// Reconfiguration without command-line options asks for confirmation. A yes
// response must continue to the normal prompts and finish with the workflow
// initialized, rather than treating a pipe as an automatic cancellation.
#[test]
fn confirms_interactive_reconfiguration() {
    let directory = committed_repository();
    let initial = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(initial.status.success());

    let output =
        run_git_flow_with_input_env(directory.path(), &["init"], "y\n\n\n\n\n\n\n\n\n\n", &[]);
    assert!(
        output.status.success(),
        "reconfiguration failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("already configured"));
    assert!(stdout.contains("Do you want to reconfigure?"));
    assert!(stdout.contains("Git flow has been initialized"));
}

// Declining reconfiguration must leave existing settings intact. The prefix
// read before and after the command is the observable persisted state, not an
// assertion about which prompt helper ran.
#[test]
fn declining_interactive_reconfiguration_preserves_existing_config() {
    let directory = committed_repository();
    let initial = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(initial.status.success());
    let initial_prefix = config_value(directory.path(), "gitflow.branch.feature.prefix");

    let output = run_git_flow_with_input_env(directory.path(), &["init"], "n\n", &[]);
    assert!(
        output.status.success(),
        "cancellation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Reconfiguration cancelled."));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.feature.prefix"),
        initial_prefix
    );
}

// Outside a repository the creation prompt is only enabled for interactive
// stdin. Declining must exit as a user decision and leave the directory empty,
// not create a repository or fall through to branch-name prompts.
#[test]
fn declining_repository_creation_leaves_directory_untouched() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let config = config_env(&global_file);
    let mut env = super::support::borrowed_env(&config);
    env.push(("GIT_FLOW_ASSUME_INTERACTIVE", "1"));

    let output = run_git_flow_with_input_env(directory.path(), &["init"], "n\n", &env);
    assert_eq!(output.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("Create one? [y/N]"));
    assert!(stderr.contains("no git repository. Run 'git init' first, or re-run with --init"));
    assert!(!stdout.contains("Branch name for production releases"));
    assert_eq!(
        std::fs::read_dir(directory.path())
            .expect("read invocation directory")
            .count(),
        0
    );
}

// The creation prompt's default is no: a bare Enter must have the same
// non-destructive result as an explicit decline.
#[test]
fn empty_repository_creation_answer_declines() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let config = config_env(&global_file);
    let mut env = super::support::borrowed_env(&config);
    env.push(("GIT_FLOW_ASSUME_INTERACTIVE", "1"));

    let output = run_git_flow_with_input_env(directory.path(), &["init"], "\n", &env);
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--init"));
    assert!(!directory.path().join(".git").exists());
}

// Accepting repository creation must preserve the remaining interactive
// answers. Resolving `custom-main` before `git init` ensures no stray default
// `main` branch is created and proves the prompt's input stream was not lost.
#[test]
fn accepting_repository_creation_uses_later_interactive_answers() {
    let directory = tempfile::tempdir().expect("create invocation directory");
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let config = config_env(&global_file);
    let mut env = super::support::borrowed_env(&config);
    env.push(("GIT_FLOW_ASSUME_INTERACTIVE", "1"));
    let input =
        "y\ncustom-main\ncustom-dev\nfeature/\nfix/\nrefactor/\nrelease/\nhotfix/\nsupport/\n\n";

    let output = run_git_flow_with_input_env(directory.path(), &["init"], input, &env);
    assert!(
        output.status.success(),
        "interactive repository creation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Create one? [y/N]"));
    assert!(stdout.contains("Branch name for production releases"));
    assert!(branch_exists(directory.path(), "custom-main"));
    assert!(branch_exists(directory.path(), "custom-dev"));
    assert!(!branch_exists(directory.path(), "main"));
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.custom-main.type"),
        "base"
    );
}
