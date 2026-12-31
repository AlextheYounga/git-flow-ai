use super::support::{git, git_flow, initialize, repository};

// The optional worktree column identifies linked checkouts relative to the main
// repository and marks hand-created worktrees so cleanup ownership is visible.
#[test]
fn lists_linked_worktree_path_and_unmanaged_status() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(
        directory.path(),
        &["feature", "start", "shared", "--no-fetch"],
    );
    assert!(started.status.success());
    git(directory.path(), &["checkout", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/shared");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            destination.to_str().expect("UTF-8 worktree path"),
            "feature/shared",
        ],
    );

    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("Feature branches:\n"));
    assert!(output.contains("../"));
    assert!(output.contains("(unmanaged)"));
    let row = output
        .lines()
        .find(|line| line.contains("shared"))
        .expect("shared topic row");
    assert!(!row.contains('['), "{row}");
}

// Missing linked directories remain visible until prune: the listed branch is
// marked missing, and provenance still distinguishes a git-flow-owned entry
// from one Git created independently.
#[test]
fn marks_missing_worktrees_and_preserves_unmanaged_provenance() {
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
        &["branch", "feature/managed-missing", "develop"],
    );
    git(
        directory.path(),
        &["branch", "feature/handmade-missing", "develop"],
    );
    let managed_path = worktree_root.path().join("feature/managed-missing");
    let handmade_path = worktree_root.path().join("feature/handmade-missing");
    let managed = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/managed-missing",
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(managed.status.success());
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            handmade_path
                .to_str()
                .expect("UTF-8 handmade worktree path"),
            "feature/handmade-missing",
        ],
    );
    std::fs::remove_dir_all(&managed_path).expect("remove managed worktree directory");
    std::fs::remove_dir_all(&handmade_path).expect("remove handmade worktree directory");

    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    assert!(output.contains("managed-missing"));
    assert!(output.contains("handmade-missing"));
    assert!(output.contains("(missing)"));
    let unmanaged_row = output
        .lines()
        .find(|line| line.contains("handmade-missing"))
        .expect("handmade branch row");
    assert!(unmanaged_row.contains("(missing)"));
    assert!(unmanaged_row.contains("(unmanaged)"));
    let managed_row = output
        .lines()
        .find(|line| line.contains("managed-missing"))
        .expect("managed branch row");
    assert!(managed_row.contains("(missing)"));
    assert!(!managed_row.contains("(unmanaged)"));
}

// Worktree change counts are Git's normal porcelain entries, including
// untracked files even when user status configuration hides them; nested
// untracked files collapse to their directory entry, and paths are relative
// to the main worktree from every invocation directory.
#[test]
fn counts_porcelain_changes_and_uses_main_worktree_relative_paths() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["branch", "feature/worktree-count", "develop"],
    );
    let worktree_root = tempfile::tempdir().expect("create worktree destination");
    let destination = worktree_root.path().join("feature/worktree-count");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            destination.to_str().expect("UTF-8 worktree path"),
            "feature/worktree-count",
        ],
    );
    git(
        directory.path(),
        &["config", "status.showUntrackedFiles", "no"],
    );
    std::fs::write(destination.join("README.md"), "modified tracked content")
        .expect("modify tracked file");
    let nested = destination.join("build");
    std::fs::create_dir(&nested).expect("create untracked directory");
    std::fs::write(nested.join("one.o"), "one").expect("write first nested file");
    std::fs::write(nested.join("two.o"), "two").expect("write second nested file");

    let from_main = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(from_main.status.success());
    let from_worktree = git_flow(&destination, &["feature", "list", "--worktrees"]);
    assert!(from_worktree.status.success());
    assert_eq!(from_main.stdout, from_worktree.stdout);
    let output = String::from_utf8_lossy(&from_main.stdout);
    let row = output
        .lines()
        .find(|line| line.contains("worktree-count"))
        .expect("worktree-count row");
    assert!(row.contains("../"), "{row}");
    assert!(row.contains("[2]"), "{row}");
    assert!(row.contains("(unmanaged)"), "{row}");
}

// A topic checked out in the main worktree has no linked-worktree path, so its
// worktree column is a dash; linked checkouts remain visible as separate rows.
#[test]
fn shows_a_dash_for_topics_checked_out_in_the_main_worktree() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(
        directory.path(),
        &["feature", "start", "main-checkout", "--no-fetch"],
    );
    assert!(started.status.success());
    git(
        directory.path(),
        &["branch", "feature/linked-checkout", "develop"],
    );
    let worktree_root = tempfile::tempdir().expect("create linked worktree root");
    let linked_path = worktree_root.path().join("linked");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            linked_path.to_str().expect("UTF-8 linked worktree path"),
            "feature/linked-checkout",
        ],
    );

    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(listing.status.success());
    let output = String::from_utf8_lossy(&listing.stdout);
    let main_row = output
        .lines()
        .find(|line| line.contains("main-checkout"))
        .expect("main-checkout row");
    assert!(main_row.trim_end().ends_with("  -"), "{main_row}");
    let linked_row = output
        .lines()
        .find(|line| line.contains("linked-checkout"))
        .expect("linked-checkout row");
    assert!(linked_row.contains("../"), "{linked_row}");
    assert!(linked_row.contains("(unmanaged)"), "{linked_row}");
}

// The two user-facing worktree listings must interpret marker values by their
// boolean meaning: padded true remains managed, while false or a multiline
// value is unmanaged rather than being promoted by bulk-output parsing.
#[test]
fn worktree_listings_agree_on_marker_values() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/marker", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let path = worktree_root.path().join("marker");
    let added = git_flow(
        directory.path(),
        &[
            "worktree",
            "add",
            "feature/marker",
            "--path",
            path.to_str().expect("UTF-8 worktree path"),
            "--quiet",
            "--no-cd",
        ],
    );
    assert!(added.status.success());

    for (value, expected_managed) in [(" true ", true), ("false", false), ("true\nfalse", false)] {
        git(
            directory.path(),
            &["config", "gitflow.worktree.feature/marker.managed", value],
        );

        let topic_list = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
        assert!(topic_list.status.success());
        let row = String::from_utf8_lossy(&topic_list.stdout)
            .lines()
            .find(|line| line.contains("marker"))
            .expect("topic marker row")
            .to_owned();
        assert_eq!(
            row.contains("(unmanaged)"),
            !expected_managed,
            "{value:?}: {row}"
        );

        let all_worktrees = git_flow(directory.path(), &["worktree", "list"]);
        assert!(all_worktrees.status.success());
        let row = String::from_utf8_lossy(&all_worktrees.stdout)
            .lines()
            .find(|line| line.contains("feature/marker"))
            .expect("worktree marker row")
            .to_owned();
        assert_eq!(
            row.contains("(unmanaged)"),
            !expected_managed,
            "{value:?}: {row}"
        );
    }
}

// A linked checkout whose Git metadata is unusable is still listed by its
// administrative path; only that row loses its change count and emits a
// warning, while healthy worktrees continue to report normally.
#[test]
fn status_failure_degrades_only_the_affected_worktree_row() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/broken", "develop"]);
    git(directory.path(), &["branch", "feature/healthy", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let broken_path = worktree_root.path().join("broken");
    let healthy_path = worktree_root.path().join("healthy");
    for (path, branch) in [
        (&broken_path, "feature/broken"),
        (&healthy_path, "feature/healthy"),
    ] {
        git(
            directory.path(),
            &[
                "worktree",
                "add",
                path.to_str().expect("UTF-8 worktree path"),
                branch,
            ],
        );
    }
    std::fs::write(broken_path.join(".git"), "gitdir: /definitely/not/here\n")
        .expect("break the worktree Git link");

    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(
        listing.status.success(),
        "list failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let output = String::from_utf8_lossy(&listing.stdout);
    let broken_row = output
        .lines()
        .find(|line| line.contains("broken"))
        .expect("broken worktree row");
    assert!(broken_row.contains("../"), "{broken_row}");
    assert!(!broken_row.contains('['), "{broken_row}");
    let healthy_row = output
        .lines()
        .find(|line| line.contains("healthy"))
        .expect("healthy worktree row");
    assert!(healthy_row.contains("../"), "{healthy_row}");
    assert!(!healthy_row.contains("(missing)"), "{healthy_row}");
    let warning = String::from_utf8_lossy(&listing.stderr);
    assert_eq!(warning.lines().count(), 1, "{warning}");
    assert!(
        warning.contains(&format!(
            "failed to check status of worktree at {}",
            broken_path.display()
        )),
        "{warning}"
    );
}

// A file replacing a recorded worktree is unusable just like a missing
// directory; the list marks it missing without trying Git status or warning.
#[test]
fn marks_a_non_directory_worktree_path_as_missing() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["branch", "feature/replaced", "develop"]);
    let worktree_root = tempfile::tempdir().expect("create worktree root");
    let path = worktree_root.path().join("replaced");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            path.to_str().expect("UTF-8 worktree path"),
            "feature/replaced",
        ],
    );
    std::fs::remove_dir_all(&path).expect("remove worktree directory");
    std::fs::write(&path, "not a worktree").expect("replace it with a regular file");

    let listing = git_flow(directory.path(), &["feature", "list", "--worktrees"]);
    assert!(
        listing.status.success(),
        "list failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let row = String::from_utf8_lossy(&listing.stdout)
        .lines()
        .find(|line| line.contains("replaced"))
        .expect("replaced worktree row")
        .to_owned();
    assert!(row.contains("(missing)"), "{row}");
    assert!(!row.contains('['), "{row}");
    assert!(listing.stderr.is_empty());
}
