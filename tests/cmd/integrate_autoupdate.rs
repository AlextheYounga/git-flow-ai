use super::{
    integrate_support::{
        assert_success, branch_tip, commit_on, is_ancestor, merge_count, output_text, setup,
    },
    support::{git, git_flow},
};

// A divergent parent integration creates a merge commit, and the configured
// auto-update child receives both sides of that merge before the command exits.
#[test]
fn updates_child_after_diverged_parent_merge() {
    let directory = setup();
    let parent_change = commit_on(
        directory.path(),
        "main",
        "parent.txt",
        "parent\n",
        "parent change",
    );
    let source_change = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    let merges_before = merge_count(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "integrate diverged branches");
    assert!(is_ancestor(directory.path(), &parent_change, "main"));
    assert!(is_ancestor(directory.path(), &source_change, "main"));
    assert_eq!(merge_count(directory.path(), "main"), merges_before + 1);
    assert!(is_ancestor(directory.path(), &parent_change, "develop"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "main"
    );
}

// Child selection follows parent and autoUpdate config; each child uses its own
// downstream strategy, while a disabled child stays untouched and no base ref is deleted.
#[test]
fn auto_updates_only_enabled_children_with_their_strategies() {
    let directory = setup();
    git(directory.path(), &["checkout", "-b", "staging", "main"]);
    for (key, value) in [
        ("type", "base"),
        ("parent", "main"),
        ("autoUpdate", "true"),
        ("downstreamStrategy", "rebase"),
    ] {
        git(
            directory.path(),
            &["config", &format!("gitflow.branch.staging.{key}"), value],
        );
    }
    let old_staging = commit_on(
        directory.path(),
        "staging",
        "staging.txt",
        "staging\n",
        "staging change",
    );
    git(directory.path(), &["checkout", "-b", "legacy", "main"]);
    for (key, value) in [
        ("type", "base"),
        ("parent", "main"),
        ("autoUpdate", "false"),
    ] {
        git(
            directory.path(),
            &["config", &format!("gitflow.branch.legacy.{key}"), value],
        );
    }
    let old_legacy = branch_tip(directory.path(), "legacy");
    git(
        directory.path(),
        &["config", "gitflow.branch.develop.autoUpdate", "true"],
    );
    git(
        directory.path(),
        &[
            "config",
            "gitflow.branch.develop.downstreamStrategy",
            "merge",
        ],
    );
    let source_change = commit_on(
        directory.path(),
        "develop",
        "develop.txt",
        "develop\n",
        "develop change",
    );
    let staging_merges = merge_count(directory.path(), "staging");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "integrate with multiple children");
    assert!(is_ancestor(directory.path(), &source_change, "main"));
    let parent_tip = branch_tip(directory.path(), "main");
    assert!(is_ancestor(directory.path(), &parent_tip, "staging"));
    assert_ne!(branch_tip(directory.path(), "staging"), old_staging);
    assert_eq!(merge_count(directory.path(), "staging"), staging_merges);
    assert_eq!(
        branch_tip(directory.path(), "develop"),
        branch_tip(directory.path(), "main")
    );
    assert_eq!(branch_tip(directory.path(), "legacy"), old_legacy);
    for branch in ["main", "develop", "staging", "legacy"] {
        assert!(super::support::branch_exists(directory.path(), branch));
    }
}

// Discovery output and actual update order are sorted identically across fresh
// repositories; deterministic order makes conflict progress reproducible.
#[test]
fn reports_and_updates_children_in_sorted_order() {
    for iteration in 0..5 {
        let directory = setup();
        git(
            directory.path(),
            &["config", "gitflow.branch.develop.autoUpdate", "true"],
        );
        git(
            directory.path(),
            &[
                "config",
                "gitflow.branch.develop.downstreamStrategy",
                "merge",
            ],
        );
        for branch in ["zulu", "alpha"] {
            git(directory.path(), &["checkout", "-b", branch, "main"]);
            for (key, value) in [
                ("type", "base"),
                ("parent", "main"),
                ("autoUpdate", "true"),
                ("downstreamStrategy", "merge"),
            ] {
                git(
                    directory.path(),
                    &["config", &format!("gitflow.branch.{branch}.{key}"), value],
                );
            }
        }
        let source_change = commit_on(
            directory.path(),
            "develop",
            "source.txt",
            "source\n",
            "source change",
        );

        let integrated = git_flow(directory.path(), &["integrate", "develop"]);
        assert_success(&integrated, &format!("integrate iteration {iteration}"));
        let output = output_text(&integrated);
        let found = entries_for(&output, "Found child base branch '");
        let updated = entries_for(&output, "Updating child base branch '");
        assert_eq!(found, ["alpha", "develop", "zulu"]);
        assert_eq!(updated, ["alpha", "develop", "zulu"]);
        for child in ["alpha", "develop", "zulu"] {
            assert!(is_ancestor(directory.path(), &source_change, child));
        }
    }
}

fn entries_for(output: &str, marker: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.split_once(marker).map(|(_, tail)| tail))
        .filter_map(|tail| tail.split_once('\'').map(|(name, _)| name.to_owned()))
        .collect()
}
