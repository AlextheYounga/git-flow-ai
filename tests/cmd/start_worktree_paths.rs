use super::hooks_support::install_hook;
use super::support::{
    branch_exists, git, git_flow, initialize, repository, repository_with_remote,
};

// A version filter determines the branch identity before path validation, so an
// obstruction at the requested unfiltered name cannot block the filtered
// worktree or cause the wrong branch to be created.
#[test]
fn worktree_start_uses_the_filtered_name_before_checking_path_occupancy() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    install_hook(
        directory.path(),
        "filter-flow-feature-start-version",
        "#!/bin/sh\nprintf '%s-filtered\\n' \"$1\"\n",
    );
    let pre_start_marker = worktree_root.path().join("pre-start-ran");
    install_hook(
        directory.path(),
        "pre-flow-feature-start",
        &format!("#!/bin/sh\nprintf ran > '{}'\n", pre_start_marker.display()),
    );
    let unfiltered_path = worktree_root.path().join("feature/example");
    std::fs::create_dir_all(&unfiltered_path).expect("create unfiltered obstruction");
    std::fs::write(unfiltered_path.join("keep.txt"), "preserve")
        .expect("write obstruction sentinel");

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "example",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "filtered start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let filtered_path = worktree_root.path().join("feature/example-filtered");
    assert!(branch_exists(directory.path(), "feature/example-filtered"));
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert!(filtered_path.join(".git").exists());
    assert_eq!(
        std::fs::read_to_string(pre_start_marker).expect("read pre-start hook marker"),
        "ran"
    );
    assert_eq!(
        std::fs::read_to_string(unfiltered_path.join("keep.txt"))
            .expect("read unfiltered obstruction"),
        "preserve"
    );
}

// Branch names containing additional slashes expand to nested destination
// directories, and the registered worktree still owns the complete branch name.
#[test]
fn worktree_start_creates_nested_directories_for_nested_branch_names() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "deep/nested/name",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "nested worktree start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let destination = worktree_root.path().join("feature/deep/nested/name");
    assert!(destination.join(".git").exists());
    assert!(branch_exists(directory.path(), "feature/deep/nested/name"));
    assert_eq!(
        super::support::config_value(
            directory.path(),
            "gitflow.worktree.feature/deep/nested/name.managed"
        )
        .as_deref(),
        Some("true")
    );
}

// A doomed worktree start is rejected before fetching: path preflight must not
// trigger remote work or create the branch when the destination is occupied.
#[test]
fn occupied_worktree_path_skips_fetch_and_preserves_existing_data() {
    let (directory, _remote) = repository_with_remote("origin");
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    std::fs::create_dir_all(&destination).expect("create occupied destination");
    std::fs::write(destination.join("keep.txt"), "preserve").expect("write obstruction");

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "example",
            "--worktree-path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--fetch",
            "--quiet",
        ],
    );
    assert_eq!(started.status.code(), Some(6));
    assert!(!String::from_utf8_lossy(&started.stdout).contains("Fetching from"));
    assert!(!branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        std::fs::read_to_string(destination.join("keep.txt")).expect("read obstruction"),
        "preserve"
    );
}

// If the branch has been created but its worktree parent cannot be created,
// start reports failure while preserving the branch/base metadata and leaving
// neither a provenance marker nor a stale shell destination.
#[cfg(target_os = "linux")]
#[test]
fn worktree_creation_failure_keeps_the_created_branch() {
    let directory = repository();
    initialize(directory.path());
    let template = format!("/proc/git-flow-ai-{}-{{{{ branch }}}}", std::process::id());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    let cd_file = directory.path().join("navigation");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let started = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "feature",
            "start",
            "example",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ])
        .current_dir(directory.path())
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("start a branch with an unwritable worktree parent");
    assert_eq!(started.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&started.stderr).contains("worktree"));
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.branch.feature/example.base")
            .as_deref(),
        Some("develop")
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
    assert!(
        !String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
        )
        .contains("refs/heads/feature/example")
    );
    assert!(
        std::fs::read_to_string(cd_file)
            .expect("read navigation file")
            .is_empty()
    );
}

// A linked checkout needs an existing commit to attach to; in a commitless
// repository the worktree-specific refusal must happen before creating a topic.
#[test]
fn worktree_start_refuses_a_commitless_repository() {
    let directory = tempfile::tempdir().expect("create empty repository directory");
    git(directory.path(), &["init", "--initial-branch=main"]);
    git(directory.path(), &["config", "user.name", "Test User"]);
    git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    let initialized = git_flow(
        directory.path(),
        &["init", "--defaults", "--no-create-branches"],
    );
    assert!(
        initialized.status.success(),
        "git-flow init failed: {}",
        String::from_utf8_lossy(&initialized.stderr)
    );

    let started = git_flow(
        directory.path(),
        &["feature", "start", "example", "--worktree", "--no-fetch"],
    );
    assert!(!started.status.success());
    assert!(String::from_utf8_lossy(&started.stderr).contains("repository with no commits"));
    assert!(!branch_exists(directory.path(), "feature/example"));
}

// Start checks a requested worktree destination before reporting an existing
// branch, preserving the branch tip and obstruction when both conditions hold.
#[test]
fn occupied_path_refusal_precedes_existing_branch_refusal() {
    let directory = repository();
    initialize(directory.path());
    let created = git_flow(
        directory.path(),
        &["feature", "start", "example", "--no-fetch", "--quiet"],
    );
    assert!(created.status.success());
    git(directory.path(), &["checkout", "develop"]);
    let branch_tip =
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "feature/example"]).stdout)
            .trim()
            .to_owned();
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    std::fs::create_dir_all(&destination).expect("create occupied destination");
    std::fs::write(destination.join("keep.txt"), "preserve").expect("write obstruction");
    git(
        directory.path(),
        &[
            "config",
            "gitflow.worktreePath",
            &format!("{}/{{{{ branch }}}}", worktree_root.path().display()),
        ],
    );

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "example",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert_eq!(started.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&started.stderr).contains("already exists and is not empty"));
    assert!(
        String::from_utf8_lossy(&started.stderr)
            .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "feature/example"]).stdout)
            .trim(),
        branch_tip
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
    assert!(
        !String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
        )
        .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("keep.txt")).expect("read obstruction"),
        "preserve"
    );
}

// A pre-created empty destination is safe to adopt; start should create the
// branch and register the linked checkout instead of treating the directory as
// an obstruction.
#[test]
fn worktree_start_accepts_an_empty_destination_directory() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("empty");
    std::fs::create_dir(&destination).expect("create empty destination");

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "example",
            "--worktree-path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "worktree start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(destination.join(".git").exists());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed")
            .as_deref(),
        Some("true")
    );
}
