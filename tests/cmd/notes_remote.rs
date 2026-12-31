use std::path::{Path, PathBuf};

use super::{
    notes_support::{combined, git_flow, ref_value, set_note_message, show_note},
    support::{git, initialize, repository},
};

const COMMITS_REF: &str = "refs/notes/commits";

fn bare_remote(parent: &Path, name: &str) -> PathBuf {
    let path = parent.join(name);
    git(
        parent,
        &[
            "init",
            "--bare",
            "--initial-branch=main",
            path.to_str().expect("UTF-8 remote path"),
        ],
    );
    path
}

fn repository_with_origin() -> (tempfile::TempDir, tempfile::TempDir) {
    let directory = repository();
    let remote_parent = tempfile::tempdir().expect("create remote parent");
    let remote = bare_remote(remote_parent.path(), "origin.git");
    git(
        directory.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("UTF-8 remote path"),
        ],
    );
    git(directory.path(), &["push", "origin", "main"]);
    (directory, remote_parent)
}

fn clone_from(remote: &Path) -> (tempfile::TempDir, PathBuf) {
    let parent = tempfile::tempdir().expect("create clone parent");
    let clone = parent.path().join("clone");
    git(
        parent.path(),
        &[
            "clone",
            remote.to_str().expect("UTF-8 remote path"),
            clone.to_str().expect("UTF-8 clone path"),
        ],
    );
    git(&clone, &["config", "user.name", "Test User"]);
    git(&clone, &["config", "user.email", "test@example.com"]);
    (parent, clone)
}

fn rev_parse(directory: &Path, revision: &str) -> String {
    String::from_utf8(git(directory, &["rev-parse", revision]).stdout)
        .expect("rev-parse output is UTF-8")
        .trim()
        .to_owned()
}

// `push`, `pull`, and `sync` must transfer `refs/notes/commits` between real
// clones: pushing publishes local notes, pulling merges them, and syncing
// publishes local notes after merging remote ones without losing either side.
#[test]
fn push_pull_and_sync_transfer_commits_notes_between_clones() {
    let (first, remote_parent) = repository_with_origin();
    let remote = remote_parent.path().join("origin.git");
    git(first.path(), &["commit", "--allow-empty", "-m", "second"]);
    let first_head = rev_parse(first.path(), "HEAD");
    let first_parent = rev_parse(first.path(), "HEAD~1");
    git(first.path(), &["push", "origin", "main"]);
    set_note_message(first.path(), None, "HEAD", "local note");

    let pushed = git_flow(first.path(), &["notes", "push"]);
    assert!(
        pushed.status.success(),
        "notes push failed: {}",
        combined(&pushed)
    );
    assert!(
        String::from_utf8_lossy(&pushed.stdout).contains("Pushed refs/notes/commits to origin."),
        "{}",
        String::from_utf8_lossy(&pushed.stdout)
    );
    assert_eq!(
        ref_value(&remote, COMMITS_REF),
        ref_value(first.path(), COMMITS_REF)
    );

    let (_parent, second) = clone_from(&remote);
    let pulled = git_flow(&second, &["notes", "pull"]);
    assert!(
        pulled.status.success(),
        "notes pull failed: {}",
        combined(&pulled)
    );
    assert!(
        String::from_utf8_lossy(&pulled.stdout).contains("Pulled refs/notes/commits from origin."),
        "{}",
        String::from_utf8_lossy(&pulled.stdout)
    );
    let viewed = git_flow(&second, &["notes", "view", &first_head]);
    assert!(viewed.status.success(), "{}", combined(&viewed));
    assert_eq!(String::from_utf8_lossy(&viewed.stdout), "local note\n");

    set_note_message(&second, None, &first_parent, "note from clone");
    let synced = git_flow(&second, &["notes", "sync"]);
    assert!(
        synced.status.success(),
        "notes sync failed: {}",
        combined(&synced)
    );
    assert!(
        String::from_utf8_lossy(&synced.stdout).contains("Synced refs/notes/commits with origin."),
        "{}",
        String::from_utf8_lossy(&synced.stdout)
    );
    assert_eq!(show_note(&remote, None, &first_head), "local note");
    assert_eq!(show_note(&remote, None, &first_parent), "note from clone");

    let pulled = git_flow(first.path(), &["notes", "pull"]);
    assert!(pulled.status.success(), "{}", combined(&pulled));
    assert_eq!(
        show_note(first.path(), None, &first_parent),
        "note from clone"
    );
}

// The commands are scoped to `refs/notes/commits`: they must never push or
// fetch `refs/notes/gitflow-branches` or the local-only
// `refs/notes/gitflow-prompts` ref, and they must not accept `--ref`.
#[test]
fn push_pull_and_sync_only_touch_refs_notes_commits() {
    let (first, remote_parent) = repository_with_origin();
    let remote = remote_parent.path().join("origin.git");
    set_note_message(first.path(), None, "HEAD", "shared note");
    set_note_message(
        first.path(),
        Some("gitflow-branches"),
        "HEAD",
        "branch marker",
    );
    set_note_message(
        first.path(),
        Some("gitflow-prompts"),
        "HEAD",
        "{\"message_id\":\"1\"}",
    );

    let pushed = git_flow(first.path(), &["notes", "push"]);
    assert!(pushed.status.success(), "{}", combined(&pushed));
    assert_eq!(show_note(&remote, None, "HEAD"), "shared note");
    assert_eq!(ref_value(&remote, "refs/notes/gitflow-branches"), None);
    assert_eq!(ref_value(&remote, "refs/notes/gitflow-prompts"), None);

    let (_parent, second) = clone_from(&remote);
    set_note_message(
        &second,
        Some("gitflow-branches"),
        "HEAD",
        "clone branch marker",
    );
    set_note_message(
        &second,
        Some("gitflow-prompts"),
        "HEAD",
        "{\"message_id\":\"2\"}",
    );
    let branch_ref = ref_value(&second, "refs/notes/gitflow-branches");
    let prompts_ref = ref_value(&second, "refs/notes/gitflow-prompts");

    let pulled = git_flow(&second, &["notes", "pull"]);
    assert!(pulled.status.success(), "{}", combined(&pulled));
    let synced = git_flow(&second, &["notes", "sync"]);
    assert!(synced.status.success(), "{}", combined(&synced));

    assert_eq!(
        ref_value(&second, "refs/notes/gitflow-branches"),
        branch_ref
    );
    assert_eq!(
        ref_value(&second, "refs/notes/gitflow-prompts"),
        prompts_ref
    );
    assert_eq!(ref_value(&remote, "refs/notes/gitflow-branches"), None);
    assert_eq!(ref_value(&remote, "refs/notes/gitflow-prompts"), None);
    assert_eq!(show_note(&second, None, "HEAD"), "shared note");

    for subcommand in ["push", "pull", "sync"] {
        let rejected = git_flow(second.as_path(), &["notes", subcommand, "--ref", "review"]);
        assert!(
            !rejected.status.success(),
            "{subcommand} --ref should be rejected: {}",
            combined(&rejected)
        );
        assert!(
            combined(&rejected).contains("--ref"),
            "{subcommand} --ref error: {}",
            combined(&rejected)
        );
    }
}

// Remote selection must support an explicit --remote per invocation and fall
// back to git-flow's configured remote (gitflow.origin) instead of
// hard-coding origin. Unconfigured remotes must fail clearly.
#[test]
fn remote_option_and_gitflow_origin_config_choose_the_remote() {
    let directory = repository();
    initialize(directory.path());
    let remotes_parent = tempfile::tempdir().expect("create remotes parent");
    let origin = bare_remote(remotes_parent.path(), "origin.git");
    let upstream = bare_remote(remotes_parent.path(), "upstream.git");
    git(
        directory.path(),
        &[
            "remote",
            "add",
            "origin",
            origin.to_str().expect("UTF-8 origin path"),
        ],
    );
    git(
        directory.path(),
        &[
            "remote",
            "add",
            "upstream",
            upstream.to_str().expect("UTF-8 upstream path"),
        ],
    );
    git(directory.path(), &["push", "origin", "main", "develop"]);
    git(directory.path(), &["push", "upstream", "main", "develop"]);
    set_note_message(directory.path(), None, "HEAD", "note");

    let explicit = git_flow(directory.path(), &["notes", "push", "--remote", "upstream"]);
    assert!(explicit.status.success(), "{}", combined(&explicit));
    assert_eq!(
        ref_value(&upstream, COMMITS_REF),
        ref_value(directory.path(), COMMITS_REF)
    );
    assert_eq!(ref_value(&origin, COMMITS_REF), None);
    assert!(
        String::from_utf8_lossy(&explicit.stdout)
            .contains("Pushed refs/notes/commits to upstream.")
    );

    git(directory.path(), &["config", "gitflow.origin", "upstream"]);
    set_note_message(directory.path(), None, "HEAD", "updated note");
    let configured = git_flow(directory.path(), &["notes", "push"]);
    assert!(configured.status.success(), "{}", combined(&configured));
    assert_eq!(show_note(&upstream, None, "HEAD"), "updated note");
    assert_eq!(ref_value(&origin, COMMITS_REF), None);

    let missing = git_flow(directory.path(), &["notes", "push", "--remote", "missing"]);
    assert_eq!(missing.status.code(), Some(3), "{}", combined(&missing));
    assert!(
        combined(&missing).contains("No remote 'missing' configured"),
        "{}",
        combined(&missing)
    );
}

// No-op states must be informative and non-failing: pushing without local
// notes and pulling/syncing without remote notes must report what was skipped
// and leave both sides untouched.
#[test]
fn push_pull_and_sync_report_noop_states() {
    let (directory, remote_parent) = repository_with_origin();
    let remote = remote_parent.path().join("origin.git");

    let push = git_flow(directory.path(), &["notes", "push"]);
    assert!(push.status.success(), "{}", combined(&push));
    assert_eq!(
        String::from_utf8_lossy(&push.stdout),
        "No local notes ref refs/notes/commits; nothing to push.\n"
    );
    assert_eq!(ref_value(&remote, COMMITS_REF), None);

    let pull = git_flow(directory.path(), &["notes", "pull"]);
    assert!(pull.status.success(), "{}", combined(&pull));
    assert_eq!(
        String::from_utf8_lossy(&pull.stdout),
        "No notes ref refs/notes/commits on remote origin; nothing to pull.\n"
    );

    let sync = git_flow(directory.path(), &["notes", "sync"]);
    assert!(sync.status.success(), "{}", combined(&sync));
    assert_eq!(
        String::from_utf8_lossy(&sync.stdout),
        "No notes ref refs/notes/commits to sync with origin.\n"
    );

    set_note_message(directory.path(), None, "HEAD", "only local");
    let sync = git_flow(directory.path(), &["notes", "sync"]);
    assert!(sync.status.success(), "{}", combined(&sync));
    assert!(String::from_utf8_lossy(&sync.stdout).contains("Pushed refs/notes/commits to origin."));
    assert_eq!(show_note(&remote, None, "HEAD"), "only local");
}

// A non-fast-forward push must be refused so a diverged clone cannot silently
// discard remote notes; the error must point to `sync`, which merges notes on
// different commits and publishes the union.
#[test]
fn push_refuses_to_overwrite_diverged_remote_notes_and_sync_merges_them() {
    let (first, remote_parent) = repository_with_origin();
    let remote = remote_parent.path().join("origin.git");
    git(first.path(), &["commit", "--allow-empty", "-m", "second"]);
    git(first.path(), &["commit", "--allow-empty", "-m", "third"]);
    git(first.path(), &["push", "origin", "main"]);
    let second = rev_parse(first.path(), "HEAD~1");
    let third = rev_parse(first.path(), "HEAD");
    set_note_message(first.path(), None, "HEAD~2", "base");
    let pushed = git_flow(first.path(), &["notes", "push"]);
    assert!(pushed.status.success(), "{}", combined(&pushed));

    let (_parent, clone) = clone_from(&remote);
    let pulled = git_flow(&clone, &["notes", "pull"]);
    assert!(pulled.status.success(), "{}", combined(&pulled));

    set_note_message(first.path(), None, &second, "from first");
    let pushed = git_flow(first.path(), &["notes", "push"]);
    assert!(pushed.status.success(), "{}", combined(&pushed));
    let remote_after_first = ref_value(&remote, COMMITS_REF);

    set_note_message(&clone, None, &third, "from clone");
    let pushed = git_flow(&clone, &["notes", "push"]);
    assert!(!pushed.status.success(), "diverged push must fail");
    let error = combined(&pushed);
    assert!(error.contains("git flow notes sync"), "{error}");
    assert_eq!(ref_value(&remote, COMMITS_REF), remote_after_first);

    let synced = git_flow(&clone, &["notes", "sync"]);
    assert!(synced.status.success(), "{}", combined(&synced));
    assert_eq!(show_note(&remote, None, &second), "from first");
    assert_eq!(show_note(&remote, None, &third), "from clone");

    let pulled = git_flow(first.path(), &["notes", "pull"]);
    assert!(pulled.status.success(), "{}", combined(&pulled));
    assert_eq!(show_note(first.path(), None, &third), "from clone");
}

// When both sides edited the same note, sync must stop before pushing and
// leave the remote note untouched. Its error must give the native git
// recovery commands, and both --abort and resolving NOTES_MERGE_WORKTREE plus
// --commit must leave the repository usable.
#[test]
fn sync_stops_on_conflicting_note_edits_and_supports_recovery() {
    let (first, remote_parent) = repository_with_origin();
    let remote = remote_parent.path().join("origin.git");
    let head = rev_parse(first.path(), "HEAD");
    set_note_message(first.path(), None, "HEAD", "base");
    let pushed = git_flow(first.path(), &["notes", "push"]);
    assert!(pushed.status.success(), "{}", combined(&pushed));

    let (_parent, clone) = clone_from(&remote);
    let pulled = git_flow(&clone, &["notes", "pull"]);
    assert!(pulled.status.success(), "{}", combined(&pulled));

    set_note_message(first.path(), None, &head, "remote version");
    let pushed = git_flow(first.path(), &["notes", "push"]);
    assert!(pushed.status.success(), "{}", combined(&pushed));
    let remote_before = ref_value(&remote, COMMITS_REF);

    set_note_message(&clone, None, &head, "local version");
    let conflicted = git_flow(&clone, &["notes", "sync"]);
    assert!(!conflicted.status.success(), "conflicting sync must fail");
    let error = combined(&conflicted);
    assert!(error.contains("merge remote notes"), "{error}");
    assert!(error.contains("merge --commit"), "{error}");
    assert!(error.contains("merge --abort"), "{error}");
    assert_eq!(ref_value(&remote, COMMITS_REF), remote_before);
    assert_eq!(show_note(&remote, None, &head), "remote version");

    git(
        &clone,
        &["notes", "--ref=refs/notes/commits", "merge", "--abort"],
    );
    assert_eq!(show_note(&clone, None, &head), "local version");
    assert!(
        !clone.join(".git/NOTES_MERGE_WORKTREE").join(&head).exists(),
        "aborted conflict file should be gone"
    );
    assert!(!clone.join(".git/NOTES_MERGE_REF").exists());

    let conflicted = git_flow(&clone, &["notes", "sync"]);
    assert!(
        !conflicted.status.success(),
        "conflicting sync must fail again"
    );
    let merge_file = clone.join(".git/NOTES_MERGE_WORKTREE").join(&head);
    assert!(merge_file.is_file(), "merge worktree entry missing");
    std::fs::write(&merge_file, "resolved combined note").expect("write resolved note");
    git(
        &clone,
        &["notes", "--ref=refs/notes/commits", "merge", "--commit"],
    );
    assert_eq!(show_note(&clone, None, &head), "resolved combined note");

    let synced = git_flow(&clone, &["notes", "sync"]);
    assert!(
        synced.status.success(),
        "sync after resolution: {}",
        combined(&synced)
    );
    assert_eq!(show_note(&remote, None, &head), "resolved combined note");
}
