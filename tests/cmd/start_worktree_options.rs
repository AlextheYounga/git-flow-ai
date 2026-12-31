use std::process::Command;

use super::support::{git, git_flow, initialize, repository, repository_with_remote};

// Worktree creation flags are an ordered override group so scripts can append
// an explicit opt-in or opt-out after defaults assembled elsewhere.
#[test]
fn start_worktree_flags_use_the_last_ordered_intent() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );

    let opted_out = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "without-worktree",
            "--worktree",
            "--no-worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        opted_out.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&opted_out.stderr)
    );
    assert!(
        !worktree_root
            .path()
            .join("feature/without-worktree")
            .exists()
    );

    let opted_in = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "with-worktree",
            "--no-worktree",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        opted_in.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&opted_in.stderr)
    );
    assert!(worktree_root.path().join("feature/with-worktree").is_dir());
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "feature/without-worktree"
    );
}

// The per-topic default remains effective when no CLI worktree flag is present,
// while --no-worktree explicitly keeps the ordinary checked-out branch flow.
#[test]
fn no_worktree_flag_overrides_a_topic_type_default() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.worktree", "true"],
    );

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "ordinary",
            "--no-worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(!worktree_root.path().join("feature/ordinary").exists());
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "feature/ordinary"
    );
}

// An explicit base is shared by the new branch, its linked checkout, and the
// recorded git-flow base; starting from another branch must not move the caller.
#[test]
fn worktree_start_uses_its_explicit_base_without_moving_the_caller() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "main"]);
    std::fs::write(directory.path().join("main-only.txt"), "main tip")
        .expect("write main-only content");
    git(directory.path(), &["add", "main-only.txt"]);
    git(directory.path(), &["commit", "-m", "Advance main"]);
    let main_tip = String::from_utf8_lossy(&git(directory.path(), &["rev-parse", "main"]).stdout)
        .trim()
        .to_owned();
    git(directory.path(), &["checkout", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/custom-base");

    let started = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "custom-base",
            "main",
            "--worktree-path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--no-fetch",
            "--no-note",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "feature/custom-base"]).stdout
        )
        .trim(),
        main_tip
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&destination, &["rev-parse", "HEAD"]).stdout).trim(),
        main_tip
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.branch.feature/custom-base.base")
            .as_deref(),
        Some("main")
    );
}

// Running start inside a linked checkout still resolves the configured worktree
// template from the main repository and leaves the invoking branch checked out.
#[test]
fn worktree_start_from_a_linked_checkout_uses_the_main_repository_template() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    git(directory.path(), &["branch", "runner", "develop"]);
    let runner_path = worktree_root.path().join("runner");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            runner_path.to_str().expect("UTF-8 runner path"),
            "runner",
        ],
    );

    let started = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "feature",
            "start",
            "from-linked",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ])
        .current_dir(&runner_path)
        .output()
        .expect("start a topic from a linked checkout");
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let destination = worktree_root.path().join("feature/from-linked");
    assert!(destination.join(".git").exists());
    assert_eq!(
        String::from_utf8_lossy(&git(&runner_path, &["branch", "--show-current"]).stdout).trim(),
        "runner"
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&destination, &["branch", "--show-current"]).stdout).trim(),
        "feature/from-linked"
    );
    assert_eq!(
        super::support::config_value(
            directory.path(),
            "gitflow.worktree.feature/from-linked.managed"
        )
        .as_deref(),
        Some("true")
    );
}

// A branch-type default creates a worktree when the command leaves that intent
// untouched, while the existing opt-out test verifies it can still be disabled.
#[test]
fn worktree_type_default_creates_a_managed_checkout() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let template = format!("{}/{{{{ branch }}}}", worktree_root.path().display());
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", &template],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.feature.worktree", "true"],
    );

    let started = git_flow(
        directory.path(),
        &["feature", "start", "defaulted", "--no-fetch", "--quiet"],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let destination = worktree_root.path().join("feature/defaulted");
    assert!(destination.join(".git").exists());
    assert_eq!(
        super::support::config_value(
            directory.path(),
            "gitflow.worktree.feature/defaulted.managed"
        )
        .as_deref(),
        Some("true")
    );
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
}

// Fetch flags retain their existing precedence when worktree creation is
// enabled: --no-fetch suppresses the remote operation and --fetch forces it.
#[test]
fn worktree_start_preserves_fetch_flag_behavior() {
    let (directory, _remote) = repository_with_remote("origin");
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let no_fetch_path = worktree_root.path().join("no-fetch");
    let no_fetch = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "without-fetch",
            "--worktree-path",
            no_fetch_path.to_str().expect("UTF-8 no-fetch path"),
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        no_fetch.status.success(),
        "no-fetch start failed: {}",
        String::from_utf8_lossy(&no_fetch.stderr)
    );
    assert!(!String::from_utf8_lossy(&no_fetch.stdout).contains("Fetching from"));
    assert!(no_fetch_path.join(".git").exists());

    let fetch_path = worktree_root.path().join("fetch");
    let fetch = git_flow(
        directory.path(),
        &[
            "feature",
            "start",
            "with-fetch",
            "--worktree-path",
            fetch_path.to_str().expect("UTF-8 fetch path"),
            "--fetch",
            "--quiet",
        ],
    );
    assert!(
        fetch.status.success(),
        "fetch start failed: {}",
        String::from_utf8_lossy(&fetch.stderr)
    );
    assert!(String::from_utf8_lossy(&fetch.stdout).contains("Fetching from"));
    assert!(fetch_path.join(".git").exists());
}
