use super::support::{git, git_flow, initialize, repository};

// Adding the optional column leaves ordinary branch-list output unchanged, and
// branches with no linked checkout all receive a dash.
#[test]
fn worktree_column_is_opt_in_and_dashes_without_linked_checkouts() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(
        directory.path(),
        &["feature", "start", "in-main", "--no-fetch"],
    );
    assert!(started.status.success());
    git(
        directory.path(),
        &["branch", "feature/no-worktree", "develop"],
    );

    let plain = git_flow(directory.path(), &["feature", "list"]);
    assert!(plain.status.success());
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "Feature branches:\n  in-main\n  no-worktree\n"
    );

    let with_worktrees = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(with_worktrees.status.success());
    let output = String::from_utf8_lossy(&with_worktrees.stdout);
    assert!(output.contains("Feature branches:\n"));
    for name in ["in-main", "no-worktree"] {
        let row = output
            .lines()
            .find(|line| line.contains(name))
            .expect("branch row");
        assert!(row.trim_end().ends_with('-'), "{row}");
    }
}

// The plural long option is the public spelling; rejecting the singular form
// and advertising no shorthand avoids silently widening the command interface.
#[test]
fn worktree_column_uses_only_the_plural_long_flag() {
    let directory = repository();
    initialize(directory.path());

    let singular = git_flow(directory.path(), &["feature", "list", "--worktree"]);
    assert!(!singular.status.success());
    assert!(singular.stdout.is_empty());
    assert!(String::from_utf8_lossy(&singular.stderr).contains("--worktree"));

    let help = git_flow(directory.path(), &["feature", "list", "--help"]);
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("--worktrees"));
    assert!(!help_text.contains("-w,"));
}

// With no topic rows, adding the optional column does not replace the existing
// explicit empty-list result with a header or a worktree-query artifact.
#[test]
fn worktree_column_keeps_the_empty_topic_result() {
    let directory = repository();
    initialize(directory.path());

    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(listing.status.success());
    assert_eq!(
        String::from_utf8_lossy(&listing.stdout),
        "No feature branches found\n"
    );
}

// The generic topic command registration exposes --worktrees to custom topic
// types as well as the built-in feature, release and hotfix commands.
#[test]
fn custom_topic_types_can_list_their_worktree_paths() {
    let directory = repository();
    initialize(directory.path());
    let configured = git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "spike",
            "develop",
            "--prefix=spike/",
        ],
    );
    assert!(
        configured.status.success(),
        "topic configuration failed: {}",
        String::from_utf8_lossy(&configured.stderr)
    );
    git(directory.path(), &["branch", "spike/example", "develop"]);
    let destination = directory.path().join("worktrees/spike-example");
    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "spike/example",
            "--path",
            destination.to_str().expect("UTF-8 worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(added.status.success());

    let listing = git_flow(directory.path(), &["spike", "list", "--worktrees"]);
    assert!(
        listing.status.success(),
        "custom topic list failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let output = String::from_utf8_lossy(&listing.stdout);
    let row = output
        .lines()
        .find(|line| line.contains("example"))
        .expect("custom topic branch row");
    assert!(row.contains("worktrees/spike-example"), "{row}");
    assert!(!row.contains("(unmanaged)"), "{row}");
}
