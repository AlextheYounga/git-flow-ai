use super::support::{git, git_flow, repository, repository_with_remote};
use std::fs;

// Rebase replaces commit IDs, so an opted-in topic's note must be copied to
// the rewritten anchor rather than remaining attached to an unreachable commit.
#[test]
fn preserves_note_during_rebase_update() {
    let directory = repository();
    super::support::initialize(directory.path());
    let started = git_flow(directory.path(), &["feature", "start", "example", "--note", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    git(directory.path(), &["notes", "add", "-m", "branch context", "HEAD"]);
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["commit", "--allow-empty", "-m", "advance develop"]);
    git(directory.path(), &["checkout", "feature/example"]);

    let updated = git_flow(directory.path(), &["feature", "update", "example", "--rebase"]);
    assert!(
        updated.status.success(),
        "update failed: {}{}",
        String::from_utf8_lossy(&updated.stdout),
        String::from_utf8_lossy(&updated.stderr)
    );
    let note = git(directory.path(), &["notes", "show", "feature/example"]);
    assert_eq!(String::from_utf8_lossy(&note.stdout).trim(), "branch context");
}

// Finish integrates rewritten or squashed topic history into the parent. Its
// note must follow the rewritten anchor or attach to the squash commit.
#[test]
fn preserves_note_across_rebase_and_squash_finish() {
    for strategy in ["rebase", "squash"] {
        let directory = repository();
        super::support::initialize(directory.path());
        let started = git_flow(directory.path(), &["feature", "start", "example", "--note", "--no-fetch"]);
        assert!(started.status.success(), "{strategy}: start failed: {}", String::from_utf8_lossy(&started.stderr));
        git(directory.path(), &["notes", "add", "-m", "branch context", "HEAD"]);
        fs::write(directory.path().join("feature.txt"), "change\n").expect("write feature change");
        git(directory.path(), &["add", "feature.txt"]);
        git(directory.path(), &["commit", "-m", "feature change"]);
        git(directory.path(), &["checkout", "develop"]);
        git(directory.path(), &["commit", "--allow-empty", "-m", "advance develop"]);
        git(directory.path(), &["checkout", "feature/example"]);

        let finished = git_flow(directory.path(), &["feature", "finish", "example", &format!("--{strategy}")]);
        assert!(
            finished.status.success(),
            "{strategy}: finish failed: {}{}",
            String::from_utf8_lossy(&finished.stdout),
            String::from_utf8_lossy(&finished.stderr)
        );

        let target = if strategy == "rebase" {
            let anchor = git(
                directory.path(),
                &[
                    "log",
                    "--format=%H",
                    "--fixed-strings",
                    "--grep=docs(git): note anchor for branch feature/example",
                    "develop",
                ],
            );
            String::from_utf8_lossy(&anchor.stdout).trim().to_owned()
        } else {
            "develop".to_owned()
        };
        let note = git(directory.path(), &["notes", "show", &target]);
        assert_eq!(
            String::from_utf8_lossy(&note.stdout).trim(),
            "branch context",
            "{strategy}: note did not survive finish"
        );
    }
}

// Branch notes must be sent with publication and fetched while tracking; local
// notes that never leave the author's clone cannot provide shared context.
#[test]
fn publishes_and_tracks_branch_note() {
    let (directory, remote) = repository_with_remote("origin");
    let started = git_flow(directory.path(), &["feature", "start", "example", "--note", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    git(directory.path(), &["notes", "add", "-m", "shared context", "HEAD"]);
    let published = git_flow(directory.path(), &["feature", "publish", "example"]);
    assert!(
        published.status.success(),
        "publish failed: {}{}",
        String::from_utf8_lossy(&published.stdout),
        String::from_utf8_lossy(&published.stderr)
    );

    let clone_parent = tempfile::tempdir().expect("create clone parent");
    let clone = clone_parent.path().join("clone");
    git(
        directory.path(),
        &["clone", remote.path().to_str().expect("UTF-8 remote path"), clone.to_str().expect("UTF-8 clone path")],
    );
    git(&clone, &["config", "user.name", "Test User"]);
    git(&clone, &["config", "user.email", "test@example.com"]);
    let initialized = git_flow(&clone, &["init", "--defaults"]);
    assert!(initialized.status.success(), "init clone failed: {}", String::from_utf8_lossy(&initialized.stderr));
    let tracked = git_flow(&clone, &["feature", "track", "example"]);
    assert!(
        tracked.status.success(),
        "track failed: {}{}",
        String::from_utf8_lossy(&tracked.stdout),
        String::from_utf8_lossy(&tracked.stderr)
    );
    let note = git(&clone, &["notes", "show", "feature/example"]);
    assert_eq!(String::from_utf8_lossy(&note.stdout).trim(), "shared context");
}

// Both update and finish can stop midway through rewriting a branch. Continue
// must preserve its note only after the user resolves and completes that rewrite.
#[test]
fn preserves_note_after_conflict_continuation() {
    for operation in ["update", "finish"] {
        let directory = repository();
        super::support::initialize(directory.path());
        super::support::allow_unsafe_merge(directory.path());
        git(directory.path(), &["checkout", "develop"]);
        fs::write(directory.path().join("conflict.txt"), "base\n").expect("write base version");
        git(directory.path(), &["add", "conflict.txt"]);
        git(directory.path(), &["commit", "-m", "base"]);
        let started = git_flow(directory.path(), &["feature", "start", "example", "--note", "--no-fetch"]);
        assert!(started.status.success(), "{operation}: start failed: {}", String::from_utf8_lossy(&started.stderr));
        git(directory.path(), &["notes", "add", "-m", "branch context", "HEAD"]);
        fs::write(directory.path().join("conflict.txt"), "feature\n").expect("write feature version");
        git(directory.path(), &["add", "conflict.txt"]);
        git(directory.path(), &["commit", "-m", "feature"]);
        git(directory.path(), &["checkout", "develop"]);
        fs::write(directory.path().join("conflict.txt"), "parent\n").expect("write parent version");
        git(directory.path(), &["add", "conflict.txt"]);
        git(directory.path(), &["commit", "-m", "parent"]);
        git(directory.path(), &["checkout", "feature/example"]);

        let strategy = if operation == "update" { "--rebase" } else { "--squash" };
        let conflict = git_flow(directory.path(), &["feature", operation, "example", strategy]);
        let conflict_output =
            format!("{}{}", String::from_utf8_lossy(&conflict.stdout), String::from_utf8_lossy(&conflict.stderr));
        assert!(
            !conflict.status.success() && conflict_output.to_ascii_lowercase().contains("conflict"),
            "{operation}: expected a merge conflict, got: {conflict_output}"
        );

        fs::write(directory.path().join("conflict.txt"), "resolved\n").expect("write resolved version");
        git(directory.path(), &["add", "conflict.txt"]);
        let continued = git_flow(directory.path(), &["feature", operation, "example", "--continue"]);
        assert!(
            continued.status.success(),
            "{operation}: continue failed: {}{}",
            String::from_utf8_lossy(&continued.stdout),
            String::from_utf8_lossy(&continued.stderr)
        );

        let target = if operation == "update" {
            let anchor = git(
                directory.path(),
                &[
                    "log",
                    "--format=%H",
                    "--fixed-strings",
                    "--grep=docs(git): note anchor for branch feature/example",
                    "feature/example",
                ],
            );
            String::from_utf8_lossy(&anchor.stdout).trim().to_owned()
        } else {
            "develop".to_owned()
        };
        let note = git(directory.path(), &["notes", "show", &target]);
        assert_eq!(
            String::from_utf8_lossy(&note.stdout).trim(),
            "branch context",
            "{operation}: note did not survive continuation"
        );
    }
}

// Renaming a topic changes its ref without rewriting its anchor commit, so
// the local anchor mapping must move with the branch; later note lookup and
// rebase carry the planning note under the new name.
#[test]
fn renamed_note_survives_rename_and_rebase() {
    let directory = repository();
    super::support::initialize(directory.path());
    let started = git_flow(directory.path(), &["feature", "start", "old", "--note", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    git(directory.path(), &["notes", "add", "-m", "renamed context", "HEAD"]);
    let before = git(directory.path(), &["rev-parse", "HEAD"]);
    let renamed = git_flow(directory.path(), &["feature", "rename", "old", "new"]);
    assert!(
        renamed.status.success(),
        "rename failed: {}{}",
        String::from_utf8_lossy(&renamed.stdout),
        String::from_utf8_lossy(&renamed.stderr)
    );
    let after = git(directory.path(), &["rev-parse", "feature/new"]);
    assert_eq!(before.stdout, after.stdout, "rename must not rewrite history");
    let added = git_flow(
        directory.path(),
        &["notes", "add", "--branch", "--kind", "learned", "--message", "Renamed anchors stay writable."],
    );
    assert!(added.status.success(), "renamed branch note lookup failed: {}", String::from_utf8_lossy(&added.stderr));
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["commit", "--allow-empty", "-m", "advance develop"]);
    git(directory.path(), &["checkout", "feature/new"]);
    let updated = git_flow(directory.path(), &["feature", "update", "new", "--rebase"]);
    assert!(
        updated.status.success(),
        "rebase failed: {}{}",
        String::from_utf8_lossy(&updated.stdout),
        String::from_utf8_lossy(&updated.stderr)
    );
    let note = git(directory.path(), &["notes", "show", "feature/new"]);
    let text = String::from_utf8_lossy(&note.stdout);
    assert!(text.contains("renamed context"), "planning note lost after rename/rebase: {text}");
    assert!(text.contains("Renamed anchors stay writable."), "renamed note update lost: {text}");
}

// Branch workflows synchronize only refs/notes/commits. The old shared
// branch-identity notes ref must not be created locally or published remotely
// while renaming, updating, publishing, and tracking a topic.
#[test]
fn branch_workflows_do_not_create_or_publish_branch_notes_ref() {
    let (directory, remote) = repository_with_remote("origin");
    let started = git_flow(directory.path(), &["feature", "start", "old", "--note", "--no-fetch"]);
    assert!(started.status.success(), "start failed: {}", String::from_utf8_lossy(&started.stderr));
    git(directory.path(), &["notes", "add", "-m", "shared context", "HEAD"]);
    let renamed = git_flow(directory.path(), &["feature", "rename", "old", "new"]);
    assert!(renamed.status.success(), "rename failed: {}", String::from_utf8_lossy(&renamed.stderr));
    let published = git_flow(directory.path(), &["feature", "publish", "new"]);
    assert!(published.status.success(), "publish failed: {}", String::from_utf8_lossy(&published.stderr));

    let clone_parent = tempfile::tempdir().expect("create clone parent");
    let clone = clone_parent.path().join("clone");
    git(
        directory.path(),
        &["clone", remote.path().to_str().expect("UTF-8 remote path"), clone.to_str().expect("UTF-8 clone path")],
    );
    git(&clone, &["config", "user.name", "Test User"]);
    git(&clone, &["config", "user.email", "test@example.com"]);
    let initialized = git_flow(&clone, &["init", "--defaults"]);
    assert!(initialized.status.success(), "init clone failed: {}", String::from_utf8_lossy(&initialized.stderr));
    let tracked = git_flow(&clone, &["feature", "track", "new"]);
    assert!(tracked.status.success(), "track failed: {}", String::from_utf8_lossy(&tracked.stderr));

    for repository in [directory.path(), clone.as_path()] {
        let refs = git(repository, &["for-each-ref", "--format=%(refname)"]);
        let refs = String::from_utf8_lossy(&refs.stdout);
        assert!(
            !refs.contains("refs/notes/gitflow-branches"),
            "branch-identity notes ref was created in {}: {refs}",
            repository.display()
        );
    }
    let remote_refs = git(remote.path(), &["for-each-ref", "--format=%(refname)"]);
    let refs = String::from_utf8_lossy(&remote_refs.stdout);
    assert!(!refs.contains("refs/notes/gitflow-branches"), "branch-identity notes ref was published: {refs}");
    let commits_ref = git(remote.path(), &["show-ref", "--verify", "--quiet", "refs/notes/commits"]);
    assert!(commits_ref.status.success(), "planning notes ref was not published");
}
