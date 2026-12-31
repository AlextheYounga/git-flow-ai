use super::support::{git, git_flow, repository_with_remote};

// Publishing must stop when local and remote contributors changed the same
// branch note: choosing either version would silently discard work, and the
// remote's note must remain intact after the failed synchronization.
#[test]
fn refuses_to_publish_conflicting_note_edits() {
    let (directory, remote) = repository_with_remote("origin");
    let started = git_flow(
        directory.path(),
        &["feature", "start", "first", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    git(
        directory.path(),
        &["notes", "add", "-m", "original", "HEAD"],
    );

    let published = git_flow(directory.path(), &["feature", "publish", "first"]);
    assert!(
        published.status.success(),
        "publish failed: {}",
        String::from_utf8_lossy(&published.stderr)
    );

    let clone_path = tempfile::tempdir().expect("create clone parent");
    let clone = clone_path.path().join("clone");
    git(
        directory.path(),
        &[
            "clone",
            remote.path().to_str().expect("UTF-8 remote path"),
            clone.to_str().expect("UTF-8 clone path"),
        ],
    );
    let initialized = git_flow(&clone, &["init", "--defaults"]);
    assert!(
        initialized.status.success(),
        "init clone failed: {}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    git(&clone, &["config", "user.name", "Test User"]);
    git(&clone, &["config", "user.email", "test@example.com"]);
    let tracked = git_flow(&clone, &["feature", "track", "first"]);
    assert!(
        tracked.status.success(),
        "track failed: {}",
        String::from_utf8_lossy(&tracked.stderr)
    );

    git(
        directory.path(),
        &[
            "notes",
            "add",
            "-f",
            "-m",
            "remote version",
            "feature/first",
        ],
    );
    git(directory.path(), &["push", "origin", "refs/notes/commits"]);
    git(
        &clone,
        &["notes", "add", "-f", "-m", "local version", "feature/first"],
    );

    let started = git_flow(
        &clone,
        &["feature", "start", "second", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start second failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let published = git_flow(&clone, &["feature", "publish", "second"]);
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&published.stdout),
        String::from_utf8_lossy(&published.stderr)
    );
    assert!(
        !published.status.success() && output.to_ascii_lowercase().contains("notes"),
        "expected note synchronization to refuse conflicting edits, got: {output}"
    );

    let remote_note = git(remote.path(), &["notes", "show", "feature/first"]);
    assert_eq!(
        String::from_utf8_lossy(&remote_note.stdout).trim(),
        "remote version",
        "failed synchronization must not replace the remote contributor's note"
    );
}

// A note-only topic can have no content to merge; squash finish still needs
// to attach its note to the resulting parent commit before removing the topic.
#[test]
fn preserves_note_when_squash_finishing_note_only_branch() {
    let directory = super::support::repository();
    super::support::initialize(directory.path());

    let started = git_flow(
        directory.path(),
        &["feature", "start", "note-only", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    git(directory.path(), &["notes", "add", "-m", "context", "HEAD"]);

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "note-only", "--squash"],
    );
    assert!(
        finished.status.success(),
        "finish failed: {}{}",
        String::from_utf8_lossy(&finished.stdout),
        String::from_utf8_lossy(&finished.stderr)
    );
    let note = git(directory.path(), &["notes", "show", "develop"]);
    assert_eq!(
        String::from_utf8_lossy(&note.stdout).trim(),
        "context",
        "the note must remain reachable from the parent after topic cleanup"
    );
}

// Independent note changes should merge during publication when they refer to
// different commits; rejecting all concurrent notes would make collaboration
// on separate branch context unnecessarily destructive.
#[test]
fn merges_concurrent_note_changes_on_different_commits() {
    let (directory, remote) = repository_with_remote("origin");
    let started = git_flow(
        directory.path(),
        &["feature", "start", "first", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start first failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    git(directory.path(), &["notes", "add", "-m", "first", "HEAD"]);
    let published = git_flow(directory.path(), &["feature", "publish", "first"]);
    assert!(
        published.status.success(),
        "publish first failed: {}{}",
        String::from_utf8_lossy(&published.stdout),
        String::from_utf8_lossy(&published.stderr)
    );

    let clone_parent = tempfile::tempdir().expect("create clone parent");
    let clone = clone_parent.path().join("clone");
    git(
        directory.path(),
        &[
            "clone",
            remote.path().to_str().expect("UTF-8 remote path"),
            clone.to_str().expect("UTF-8 clone path"),
        ],
    );
    git(&clone, &["config", "user.name", "Test User"]);
    git(&clone, &["config", "user.email", "test@example.com"]);
    let initialized = git_flow(&clone, &["init", "--defaults"]);
    assert!(
        initialized.status.success(),
        "init clone failed: {}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    let tracked = git_flow(&clone, &["feature", "track", "first"]);
    assert!(
        tracked.status.success(),
        "track first failed: {}{}",
        String::from_utf8_lossy(&tracked.stdout),
        String::from_utf8_lossy(&tracked.stderr)
    );

    git(
        directory.path(),
        &["notes", "add", "-m", "remote update", "main"],
    );
    git(directory.path(), &["push", "origin", "refs/notes/commits"]);
    let started = git_flow(
        &clone,
        &["feature", "start", "second", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start second failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    git(&clone, &["notes", "add", "-m", "local update", "HEAD"]);

    let published = git_flow(&clone, &["feature", "publish", "second"]);
    assert!(
        published.status.success(),
        "publish second failed: {}{}",
        String::from_utf8_lossy(&published.stdout),
        String::from_utf8_lossy(&published.stderr)
    );
    for (reference, expected) in [
        ("main", "remote update"),
        ("feature/second", "local update"),
    ] {
        let note = git(remote.path(), &["notes", "show", reference]);
        assert_eq!(
            String::from_utf8_lossy(&note.stdout).trim(),
            expected,
            "note on {reference} was lost during publication"
        );
    }
}
