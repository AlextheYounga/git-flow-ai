use super::support::{branch_exists, git, git_flow, initialize, repository};

// The path subcommand is a read-only view of the repository template and must
// return the same absolute target that worktree creation would use.
#[test]
fn reports_the_default_worktree_path_without_creating_it() {
    let directory = repository();
    initialize(directory.path());
    let expected = directory.path().join(".worktrees/feature/example");

    let path = git_flow(directory.path(), &["worktree", "path", "feature/example"]);
    assert!(
        path.status.success(),
        "worktree path failed: {}",
        String::from_utf8_lossy(&path.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&path.stdout).trim(),
        expected.display().to_string()
    );
    assert!(!expected.exists());
}

// The default location is inside the repository at `.worktrees/<branch>`, and
// init's exclude entry keeps the linked checkout out of the main working tree's
// status. Exercising creation through the CLI verifies both the path and the
// ignore behavior together.
#[test]
fn creates_default_worktree_inside_repository_and_ignores_it() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "fix/example", "develop"]);

    let added = git_flow(
        directory.path(),
        &["worktree", "add", "fix/example", "--quiet", "--no-cd"],
    );
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    let destination = directory.path().join(".worktrees/fix/example");
    assert!(destination.join(".git").exists());
    git(
        directory.path(),
        &["check-ignore", "--no-index", ".worktrees/fix/example"],
    );
    let status = git(directory.path(), &["status", "--porcelain"]);
    assert!(
        status.stdout.is_empty(),
        "default worktree directory must be ignored: {}",
        String::from_utf8_lossy(&status.stdout)
    );
}

// Adding a worktree for an existing, unoccupied branch must mark its provenance;
// later cleanup can then distinguish it from a hand-created worktree.
#[test]
fn add_creates_and_marks_a_worktree_for_an_existing_branch() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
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
    assert!(
        added.status.success(),
        "worktree add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert!(destination.is_dir());
    assert!(branch_exists(directory.path(), "feature/example"));
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.worktree.feature/example.managed"
                ]
            )
            .stdout
        )
        .trim(),
        "true"
    );

    let listing = git_flow(directory.path(), &["worktree", "list"]);
    assert!(
        listing.status.success(),
        "worktree list failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let row = String::from_utf8_lossy(&listing.stdout);
    assert!(row.contains("feature/example"));
    assert!(!row.contains("(unmanaged)"));
}

// Removing a clean linked worktree preserves its branch and clears only the
// managed marker, leaving the repository ready for a later re-add.
#[test]
fn remove_keeps_the_branch_and_clears_worktree_provenance() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    let path = destination.to_str().expect("UTF-8 worktree path");

    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/example",
            "--path",
            path,
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(added.status.success());

    let removed = git_flow(directory.path(), &["worktree", "remove", "feature/example"]);
    assert!(
        removed.status.success(),
        "worktree remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(!destination.exists());
    let marker = std::process::Command::new("git")
        .args([
            "config",
            "--local",
            "--get",
            "gitflow.worktree.feature/example.managed",
        ])
        .current_dir(directory.path())
        .output()
        .expect("read cleared worktree marker");
    assert_eq!(marker.status.code(), Some(1));
}

// Worktree removal must reject dirty content unless explicitly forced, because
// the normal operation removes the directory rather than merely freeing a ref.
#[test]
fn refuses_to_remove_a_dirty_worktree_without_force() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/example");
    let path = destination.to_str().expect("UTF-8 worktree path");
    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/example",
            "--path",
            path,
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(added.status.success());
    std::fs::write(destination.join("untracked.txt"), "keep me").expect("write untracked file");

    let removed = git_flow(directory.path(), &["worktree", "remove", "feature/example"]);
    assert_eq!(removed.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&removed.stderr).contains("--force"));
    assert!(destination.join("untracked.txt").exists());
    std::fs::write(destination.join("README.md"), "modified tracked content")
        .expect("modify tracked worktree content");
    let still_refused = git_flow(directory.path(), &["worktree", "remove", "feature/example"]);
    assert_eq!(still_refused.status.code(), Some(6));
    assert!(destination.join("README.md").exists());
    assert!(branch_exists(directory.path(), "feature/example"));
}

// A manually deleted worktree directory leaves only Git's administrative
// record; explicit removal should clear that stale record and provenance.
#[test]
fn removes_a_stale_worktree_entry_without_force() {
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
    std::fs::remove_dir_all(&destination).expect("remove worktree directory manually");

    let removed = git_flow(directory.path(), &["worktree", "remove", "feature/example"]);
    assert!(
        removed.status.success(),
        "stale worktree remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(branch_exists(directory.path(), "feature/example"));
    assert!(
        !String::from_utf8_lossy(
            &git(directory.path(), &["worktree", "list", "--porcelain"]).stdout
        )
        .contains(destination.to_str().expect("UTF-8 worktree path"))
    );
    assert_eq!(
        super::support::config_value(directory.path(), "gitflow.worktree.feature/example.managed"),
        None
    );
}

// Detached worktrees have no branch identity and therefore appear as
// unmanaged, rather than being attributed to stale branch provenance.
#[test]
fn lists_a_detached_worktree_as_unmanaged() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/example", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let destination = worktree_root.path().join("feature/example");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            destination.to_str().expect("UTF-8 worktree path"),
            "feature/example",
        ],
    );
    git(&destination, &["checkout", "--detach"]);

    let listing = git_flow(directory.path(), &["worktree", "list"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("(detached)"));
    assert!(output.contains("(unmanaged)"));
    assert!(output.contains(destination.to_str().expect("UTF-8 worktree path")));
}

// When removal would strand the invoking shell, --no-cd suppresses only the
// navigation file write; cleanup still removes the linked directory.
#[test]
fn no_cd_keeps_navigation_file_empty_when_removing_from_inside() {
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
    let cd_file = worktree_root.path().join("destination");
    std::fs::write(&cd_file, "").expect("create empty navigation file");

    let removed = std::process::Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["worktree", "remove", "feature/example", "--no-cd"])
        .current_dir(&destination)
        .env("GIT_FLOW_CD_FILE", &cd_file)
        .output()
        .expect("remove worktree from inside itself");
    assert!(
        removed.status.success(),
        "worktree remove failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(!destination.exists());
    assert!(
        std::fs::read_to_string(cd_file)
            .expect("read navigation file")
            .is_empty()
    );
}
