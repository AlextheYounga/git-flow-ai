use super::{
    integrate_support::{
        assert_success, commit_on, is_ancestor, merge_count, output_text, parent_count, setup,
    },
    support::{git, git_flow},
};

// The squash flag combines multiple source commits into one parent commit,
// preserving the resulting files while omitting the original commit ancestry.
#[test]
fn squash_override_creates_one_non_merge_commit() {
    let directory = setup();
    let first = commit_on(
        directory.path(),
        "develop",
        "a.txt",
        "a",
        "first source change",
    );
    let second = commit_on(
        directory.path(),
        "develop",
        "b.txt",
        "b",
        "second source change",
    );
    let merges_before = merge_count(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--squash"]);
    assert_success(&integrated, "squash integrate");
    let tip = super::integrate_support::branch_tip(directory.path(), "main");
    assert_ne!(tip, first);
    assert_ne!(tip, second);
    assert!(directory.path().join("a.txt").is_file());
    assert!(directory.path().join("b.txt").is_file());
    assert_eq!(merge_count(directory.path(), "main"), merges_before);
}

// Rebase rewrites the source commits onto the parent before integrating; the
// original source tip must therefore change while preserving both histories.
#[test]
fn rebase_override_rewrites_source_history() {
    let directory = setup();
    let parent_change = commit_on(
        directory.path(),
        "main",
        "parent.txt",
        "parent\n",
        "parent change",
    );
    let original_source = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    let merges_before = merge_count(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--rebase"]);
    assert_success(&integrated, "rebase integrate");
    let rebased_source = super::integrate_support::branch_tip(directory.path(), "develop");
    assert_ne!(rebased_source, original_source);
    assert!(is_ancestor(directory.path(), &parent_change, "develop"));
    assert!(is_ancestor(directory.path(), &rebased_source, "main"));
    assert_eq!(merge_count(directory.path(), "main"), merges_before);
}

// The base branch's upstream strategy is the default when no CLI override is
// given, so configured squash semantics remain effective for integration.
#[test]
fn honors_configured_upstream_squash_strategy() {
    let directory = setup();
    git(
        directory.path(),
        &[
            "config",
            "gitflow.branch.develop.upstreamStrategy",
            "squash",
        ],
    );
    let first = commit_on(
        directory.path(),
        "develop",
        "a.txt",
        "a",
        "first source change",
    );
    let second = commit_on(
        directory.path(),
        "develop",
        "b.txt",
        "b",
        "second source change",
    );
    let merges_before = merge_count(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "configured squash integrate");
    let tip = super::integrate_support::branch_tip(directory.path(), "main");
    assert_ne!(tip, first);
    assert_ne!(tip, second);
    assert_eq!(merge_count(directory.path(), "main"), merges_before);
}

// Command-specific squash config takes precedence over the branch's upstream
// strategy and changes the integrated history shape.
#[test]
fn command_config_overrides_upstream_strategy() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.squash", "true"],
    );
    let first = commit_on(
        directory.path(),
        "develop",
        "a.txt",
        "a",
        "first source change",
    );
    let second = commit_on(
        directory.path(),
        "develop",
        "b.txt",
        "b",
        "second source change",
    );
    let merges_before = merge_count(directory.path(), "main");

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "configured squash integrate");
    let tip = super::integrate_support::branch_tip(directory.path(), "main");
    assert_ne!(tip, first);
    assert_ne!(tip, second);
    assert_eq!(merge_count(directory.path(), "main"), merges_before);
}

// The explicit no-squash choice overrides command config, keeping both original
// source commits reachable from the integrated parent.
#[test]
fn no_squash_overrides_command_config() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.squash", "true"],
    );
    let first = commit_on(
        directory.path(),
        "develop",
        "a.txt",
        "a",
        "first source change",
    );
    let second = commit_on(
        directory.path(),
        "develop",
        "b.txt",
        "b",
        "second source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--no-squash"]);
    assert_success(&integrated, "no-squash integrate");
    assert!(is_ancestor(directory.path(), &first, "main"));
    assert!(is_ancestor(directory.path(), &second, "main"));
}

// `--no-ff` must create a merge commit even when the source can be fast-forwarded.
#[test]
fn no_ff_forces_merge_commit() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--no-ff"]);
    assert_success(&integrated, "no-ff integrate");
    assert_eq!(parent_count(directory.path(), "main"), 2);
}

// `--ff` overrides a configured no-ff policy, demonstrating that the flag is a
// real setting rather than a no-op on Git's default fast-forward behavior.
#[test]
fn ff_overrides_configured_no_ff() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.no-ff", "true"],
    );
    let source_tip = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--ff"]);
    assert_success(&integrated, "ff integrate");
    assert_eq!(
        super::integrate_support::branch_tip(directory.path(), "main"),
        source_tip
    );
    assert_eq!(parent_count(directory.path(), "main"), 1);
}

// Integrate does not register the finish-only ff-only option; rejecting it
// prevents callers from assuming the operation has a fast-forward guarantee.
#[test]
fn rejects_ff_only_flag() {
    let directory = setup();
    let integrated = git_flow(directory.path(), &["integrate", "develop", "--ff-only"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("unexpected argument"));
}

// The finish-only ff-only config key is inert for integrate, which still allows
// a divergent parent merge to create the normal two-parent merge commit.
#[test]
fn ignores_ff_only_config_key() {
    let directory = setup();
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.ff-only", "true"],
    );
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    commit_on(
        directory.path(),
        "main",
        "parent.txt",
        "parent\n",
        "parent change",
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "integrate with inert ff-only config");
    assert_eq!(parent_count(directory.path(), "main"), 2);
}
