use super::support::{branch_exists, git, git_flow, initialize, repository};

// Every worktree subcommand, including read-only path/list operations, requires
// initialized git-flow config; refusing early prevents partial behavior based
// on guessed defaults.
#[test]
fn worktree_subcommands_require_initialization() {
    let directory = repository();
    git(directory.path(), &["branch", "feature/example", "main"]);
    for arguments in [
        vec!["worktree", "add", "feature/example"],
        vec!["worktree", "remove", "feature/example"],
        vec!["worktree", "list"],
        vec!["worktree", "prune"],
        vec!["worktree", "path", "feature/example"],
    ] {
        let output = git_flow(directory.path(), &arguments);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("not initialized"));
    }
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
        )
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count(),
        1
    );
}

// Add reports unknown, main-checked-out and already-linked branches distinctly,
// before creating a path or changing the existing checkout.
#[test]
fn add_requires_an_existing_branch_without_an_existing_checkout() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/in-main", "develop"]);
    git(directory.path(), &["checkout", "feature/in-main"]);
    let main_checked_out = git_flow(directory.path(), &["worktree", "add", "feature/in-main"]);
    assert_eq!(main_checked_out.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&main_checked_out.stderr).contains("already checked out"));

    git(directory.path(), &["checkout", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let linked_path = worktree_root.path().join("linked");
    git(directory.path(), &["branch", "feature/linked", "develop"]);
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            linked_path.to_str().expect("UTF-8 linked worktree path"),
            "feature/linked",
        ],
    );
    let already_linked = git_flow(directory.path(), &["worktree", "add", "feature/linked"]);
    assert_eq!(already_linked.status.code(), Some(4));
    let error = String::from_utf8_lossy(&already_linked.stderr);
    assert!(error.contains("feature/linked"));
    assert!(error.contains(linked_path.to_str().expect("UTF-8 linked worktree path")));

    let missing = git_flow(directory.path(), &["worktree", "add", "feature/missing"]);
    assert_eq!(missing.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("feature/missing"));
}

// Worktree add accepts an existing empty directory but refuses an occupied
// path without changing its contents or leaving a provenance marker.
#[test]
fn add_accepts_empty_paths_and_preserves_occupied_paths() {
    let directory = repository();
    initialize(directory.path());
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let occupied_path = worktree_root.path().join("occupied");
    let empty_path = worktree_root.path().join("empty");
    std::fs::create_dir(&occupied_path).expect("create occupied path");
    std::fs::write(occupied_path.join("keep.txt"), "preserve").expect("write occupant");
    std::fs::create_dir(&empty_path).expect("create empty destination directory");
    git(directory.path(), &["branch", "feature/occupied", "develop"]);
    git(directory.path(), &["branch", "feature/empty", "develop"]);

    let refused = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/occupied",
            "--path",
            occupied_path.to_str().expect("UTF-8 occupied path"),
        ],
    );
    assert_eq!(refused.status.code(), Some(6));
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains(occupied_path.to_str().expect("UTF-8 occupied path"))
    );
    assert_eq!(
        std::fs::read_to_string(occupied_path.join("keep.txt")).expect("read preserved occupant"),
        "preserve"
    );
    assert_eq!(
        super::support::config_value(
            directory.path(),
            "gitflow.worktree.feature/occupied.managed"
        ),
        None
    );

    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/empty",
            "--path",
            empty_path.to_str().expect("UTF-8 empty path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(empty_path.join(".git").exists());
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/empty.managed")
            .as_deref(),
        Some("true")
    );
}

// A relative --path is interpreted from the command's invocation directory,
// unlike the repository-relative configured path template.
#[test]
fn add_resolves_relative_path_from_invocation_directory() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let invocation_directory = directory.path().join("nested");
    std::fs::create_dir(&invocation_directory).expect("create invocation subdirectory");

    let added = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args([
            "worktree",
            "add",
            "feature/example",
            "--path",
            "sibling-checkout",
            "--quiet",
            "--no-cd",
        ])
        .current_dir(&invocation_directory)
        .output()
        .expect("add worktree from nested invocation directory");
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(invocation_directory.join("sibling-checkout/.git").exists());
    assert!(!directory.path().join("sibling-checkout").exists());
}

// The shared path template expands repository, topic type, short branch name
// and full branch independently, accepts spaced and compact placeholders, and
// remains a read-only calculation.
#[test]
fn path_expands_worktree_template_placeholders_without_creating_directories() {
    let directory = repository();
    initialize(directory.path());
    let repository_name = directory
        .path()
        .file_name()
        .expect("repository directory name")
        .to_string_lossy();
    let template = "../{{ repo }}/{{topicType}}/{{ branchName }}/{{branch}}";
    git(
        directory.path(),
        &["config", "gitflow.worktreePath", template],
    );
    let expected = directory
        .path()
        .parent()
        .expect("repository parent")
        .join(repository_name.as_ref())
        .join("feature")
        .join("example")
        .join("feature/example");

    let path = git_flow(directory.path(), &["worktree", "path", "feature/example"]);
    assert!(path.status.success());
    assert_eq!(
        String::from_utf8_lossy(&path.stdout).trim(),
        expected.display().to_string()
    );
    assert!(!expected.exists());

    git(directory.path(), &["config", "gitflow.worktreePath", ""]);
    let fallback = git_flow(directory.path(), &["worktree", "path", "feature/example"]);
    let default_path = directory
        .path()
        .parent()
        .expect("repository parent")
        .join(format!("{repository_name}-worktrees/feature/example"));
    assert!(fallback.status.success());
    assert_eq!(
        String::from_utf8_lossy(&fallback.stdout).trim(),
        default_path.display().to_string()
    );
    assert!(!default_path.exists());
}

// A leading ~/ in the repository-wide template expands against the invoking
// user's home directory before the branch-name placeholders are normalized.
#[test]
fn path_expands_home_directory_templates() {
    let directory = repository();
    initialize(directory.path());
    let home = tempfile::tempdir().expect("create alternate home directory");
    git(
        directory.path(),
        &[
            "config",
            "gitflow.worktreePath",
            "~/worktrees/{{ branchName }}",
        ],
    );

    let path = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "path", "feature/example"])
        .current_dir(directory.path())
        .env("HOME", home.path())
        .output()
        .expect("compute home-based worktree path");
    assert!(path.status.success());
    assert_eq!(
        String::from_utf8_lossy(&path.stdout).trim(),
        home.path().join("worktrees/example").display().to_string()
    );
    assert!(!home.path().join("worktrees/example").exists());
}

// Explicit worktree removal can discard untracked data only with --force;
// after authorization it removes the checkout and marker but retains the
// branch itself for later use.
#[test]
fn force_removes_a_dirty_worktree_without_deleting_its_branch() {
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
    std::fs::write(destination.join("scratch.txt"), "discard when forced")
        .expect("write untracked file");

    let refused = git_flow(directory.path(), &["worktree", "remove", "feature/example"]);
    assert_eq!(refused.status.code(), Some(6));
    assert!(destination.join("scratch.txt").exists());
    let removed = git_flow(
        directory.path(),
        &["worktree", "remove", "feature/example", "--force"],
    );
    assert!(
        removed.status.success(),
        "forced remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!destination.exists());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
}

// Removal distinguishes a branch with no linked checkout from a branch in the
// protected main worktree, and neither refusal changes the repository state.
#[test]
fn remove_refuses_missing_and_main_worktrees() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["branch", "feature/no-worktree", "develop"],
    );

    let missing = git_flow(
        directory.path(),
        &["worktree", "remove", "feature/no-worktree"],
    );
    assert_eq!(missing.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no worktree"));
    let main = git_flow(directory.path(), &["worktree", "remove", "develop"]);
    assert_eq!(main.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&main.stderr).contains("main worktree"));
    assert!(branch_exists(directory.path(), "develop"));
    assert!(branch_exists(directory.path(), "feature/no-worktree"));
}

// Explicitly naming an unmanaged checkout grants removal of that checkout
// regardless of provenance, while keeping its branch ref intact.
#[test]
fn remove_deletes_a_clean_unmanaged_worktree_but_keeps_its_branch() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("handmade");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            destination.to_str().expect("UTF-8 handmade worktree path"),
            "feature/example",
        ],
    );

    let removed = git_flow(directory.path(), &["worktree", "remove", "feature/example"]);
    assert!(
        removed.status.success(),
        "worktree remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!destination.exists());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
}

// A non-topic branch has no topic-type placeholder, and that empty value must
// collapse its surrounding separator instead of turning a relative template
// into an absolute path.
#[test]
fn path_collapses_an_empty_topic_type_for_non_topic_branches() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &[
            "config",
            "gitflow.worktreePath",
            "../worktrees/{{ topicType }}/{{ branch }}",
        ],
    );

    let path = git_flow(directory.path(), &["worktree", "path", "main"]);
    assert!(path.status.success());
    let expected = directory
        .path()
        .parent()
        .expect("repository parent")
        .join("worktrees/main");
    assert_eq!(
        String::from_utf8_lossy(&path.stdout).trim(),
        expected.display().to_string()
    );
    assert!(!expected.exists());
}
