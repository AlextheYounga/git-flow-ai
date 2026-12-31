use super::support::{branch_exists, config_value, git, git_flow, initialize, repository};

fn start_feature(directory: &std::path::Path, name: &str) {
    let start = git_flow(directory, &["feature", "start", name, "--no-fetch"]);
    assert!(
        start.status.success(),
        "feature start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
}

fn base_key(branch: &str) -> String {
    format!("gitflow.branch.{branch}.base")
}

// Renaming a topic branch moves the ref without losing its commits, so users
// can change branch identity without recreating or rebasing their work.
#[test]
fn renames_a_feature_branch_and_preserves_its_commit() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "old-feature");
    std::fs::write(directory.path().join("feature.txt"), "feature content")
        .expect("write feature content");
    git(directory.path(), &["add", "feature.txt"]);
    git(directory.path(), &["commit", "-m", "Add feature file"]);

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "old-feature", "new-feature"],
    );
    assert!(
        rename.status.success(),
        "rename failed: {}",
        String::from_utf8_lossy(&rename.stderr)
    );
    assert!(!branch_exists(directory.path(), "feature/old-feature"));
    assert!(branch_exists(directory.path(), "feature/new-feature"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["show", "feature/new-feature:feature.txt"]
            )
            .stdout
        )
        .trim(),
        "feature content"
    );
}

// Git keeps HEAD attached when the checked-out branch is renamed, and
// git-flow's recorded start point must move to the new branch key as well.
#[test]
fn renames_the_current_branch_and_moves_its_base_state() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "current-feature");

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "current-feature", "renamed-feature"],
    );
    assert!(rename.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).stdout
        )
        .trim(),
        "feature/renamed-feature"
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/renamed-feature")).as_deref(),
        Some("develop")
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/current-feature")),
        None
    );
}

// The top-level alias derives the source name and type from the checked-out
// branch, while retaining nested path components in the destination.
#[test]
fn shorthand_renames_the_current_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "with/slashes-and-dashes");

    let rename = git_flow(directory.path(), &["rename", "new/with-slashes"]);
    let output = String::from_utf8_lossy(&rename.stdout);

    assert!(
        rename.status.success(),
        "shorthand rename failed: {}",
        String::from_utf8_lossy(&rename.stderr)
    );
    assert!(output.contains(
        "Renamed branch 'feature/with/slashes-and-dashes' to 'feature/new/with-slashes'"
    ));
    assert!(!branch_exists(
        directory.path(),
        "feature/with/slashes-and-dashes"
    ));
    assert!(branch_exists(directory.path(), "feature/new/with-slashes"));
}

// A missing source branch is reported before any per-branch state can be
// written under the requested destination name.
#[test]
fn rejects_a_missing_source_branch_without_creating_destination_state() {
    let directory = repository();
    initialize(directory.path());

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "nonexistent", "new-name"],
    );
    assert_eq!(rename.status.code(), Some(5));
    assert!(!branch_exists(directory.path(), "feature/new-name"));
    assert_eq!(
        config_value(directory.path(), &base_key("feature/new-name")),
        None
    );
}

// A destination collision must be rejected before either branch's state is
// changed, preventing the existing destination from inheriting the source base.
#[test]
fn rejects_a_destination_branch_that_already_exists() {
    let directory = repository();
    initialize(directory.path());
    start_feature(directory.path(), "first-feature");
    start_feature(directory.path(), "second-feature");
    git(
        directory.path(),
        &[
            "config",
            "--local",
            &base_key("feature/second-feature"),
            "main",
        ],
    );

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "first-feature", "second-feature"],
    );
    assert_eq!(rename.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&rename.stderr)
            .contains("branch 'feature/second-feature' already exists")
    );
    assert!(branch_exists(directory.path(), "feature/first-feature"));
    assert_eq!(
        config_value(directory.path(), &base_key("feature/first-feature")).as_deref(),
        Some("develop")
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/second-feature")).as_deref(),
        Some("main")
    );
}

// Rename is guarded by the initialization boundary so default topic names
// cannot make an unconfigured repository appear ready for workflow operations.
#[test]
fn requires_git_flow_initialization() {
    let directory = repository();

    let rename = git_flow(
        directory.path(),
        &["feature", "rename", "old-name", "new-name"],
    );
    assert_eq!(rename.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rename.stderr).contains("git flow is not initialized"));
    assert!(!branch_exists(directory.path(), "feature/old-name"));
    assert!(!branch_exists(directory.path(), "feature/new-name"));
}

// A managed worktree's raw provenance marker follows the renamed ref, allowing
// worktree listing and cleanup to retain the original ownership distinction.
#[test]
fn migrates_worktree_provenance_when_renaming_a_branch() {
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
            "old",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let destination = worktree_root.path().join("feature/old");

    let renamed = git_flow(directory.path(), &["feature", "rename", "old", "new"]);
    assert!(
        renamed.status.success(),
        "rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/new.managed").as_deref(),
        Some("true")
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/old.managed"),
        None
    );
    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("new"));
    assert!(output.contains("feature/old"));
    assert!(!output.contains("(unmanaged)"));

    let removed = git_flow(directory.path(), &["worktree", "remove", "feature/new"]);
    assert!(
        removed.status.success(),
        "remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!destination.exists());
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/new.managed"),
        None
    );
}

// Provenance migration must preserve an explicit false value rather than
// turning a hand-adjusted marker into a claim of managed ownership.
#[test]
fn preserves_a_false_worktree_marker_when_renaming() {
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
            "old",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(started.status.success());
    git(
        directory.path(),
        &[
            "config",
            "--local",
            "gitflow.worktree.feature/old.managed",
            "false",
        ],
    );

    let renamed = git_flow(directory.path(), &["feature", "rename", "old", "new"]);
    assert!(renamed.status.success());
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/new.managed").as_deref(),
        Some("false")
    );
    let listing = git_flow(directory.path(), &["worktree", "list"]);
    assert!(listing.status.success());
    assert!(String::from_utf8_lossy(&listing.stdout).contains("(unmanaged)"));
}

// Renaming from a linked checkout keeps it attached to the new branch and
// migrates the exact branch spelling in both base and provenance config keys.
#[test]
fn rename_from_inside_a_worktree_preserves_dotted_mixed_case_keys() {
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
            "A.b/Cd",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let linked_path = worktree_root.path().join("feature/A.b/Cd");

    let renamed = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["feature", "rename", "A.b/Cd", "E.f/Gh"])
        .current_dir(&linked_path)
        .output()
        .expect("rename from the topic worktree");
    assert!(
        renamed.status.success(),
        "rename failed: {}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&git(&linked_path, &["branch", "--show-current"]).stdout).trim(),
        "feature/E.f/Gh"
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/E.f/Gh")).as_deref(),
        Some("develop")
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/E.f/Gh.managed").as_deref(),
        Some("true")
    );
    assert_eq!(
        config_value(directory.path(), &base_key("feature/A.b/Cd")),
        None
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.worktree.feature/A.b/Cd.managed"),
        None
    );
}
