use super::support::{git, git_flow, initialize, repository};

fn overview(directory: &std::path::Path) -> String {
    let output = git_flow(directory, &["overview"]);
    assert!(
        output.status.success(),
        "overview failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn create_branch(directory: &std::path::Path, branch: &str, start_point: &str) {
    git(directory, &["checkout", "-b", branch, start_point]);
}

fn set_config(directory: &std::path::Path, key: &str, value: &str) {
    git(directory, &["config", key, value]);
}

// The overview summarizes base relationships, topic strategies, and active
// branches in one readable report so users can check their workflow setup.
#[test]
fn shows_default_configuration_sections_and_merge_strategies() {
    let directory = repository();
    initialize(directory.path());

    let output = overview(directory.path());
    assert!(output.contains("Base branches:"));
    assert!(output.contains("Topic branch types:"));
    assert!(output.contains("Active topic branches:"));
    assert!(output.contains("main (root)"));
    assert!(output.contains("develop → main [auto-update]"));
    assert!(output.contains("Merges into"));
    assert!(output.contains("none into"));
    assert!(output.contains("none from"));
}

// Active topic branches appear with their configured type, including multiple
// types present at once, so the overview can replace manual branch inspection.
#[test]
fn shows_active_feature_and_release_branches() {
    let directory = repository();
    initialize(directory.path());
    assert!(
        git_flow(
            directory.path(),
            &["feature", "start", "my-feature", "--no-fetch"]
        )
        .status
        .success()
    );
    assert!(
        git_flow(
            directory.path(),
            &["release", "start", "1.0.0", "--no-fetch"]
        )
        .status
        .success()
    );

    let output = overview(directory.path());
    assert!(output.contains("feature/my-feature (feature)"));
    assert!(output.contains("release/1.0.0 (release)"));
}

// Custom branch names and prefixes must be reflected in the report rather
// than being replaced by the built-in defaults.
#[test]
fn shows_custom_base_names_and_topic_prefixes() {
    let directory = repository();
    let init = git_flow(
        directory.path(),
        &[
            "init",
            "--main",
            "custom-main",
            "--develop",
            "custom-dev",
            "--feature",
            "f/",
            "--bugfix",
            "b/",
            "--release",
            "r/",
            "--hotfix",
            "h/",
            "--support",
            "s/",
            "--tag",
            "v",
        ],
    );
    assert!(
        init.status.success(),
        "custom init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    let output = overview(directory.path());
    assert!(output.contains("custom-dev → custom-main [auto-update]"));
    assert!(output.contains("custom-main (root)"));
    for prefix in ["f/", "r/", "h/", "s/"] {
        assert!(output.contains(&format!("{prefix}*:")));
    }
}

// The branch currently checked out is marked in the active section so users
// can identify their current context without consulting Git separately.
#[test]
fn marks_the_current_topic_branch() {
    let directory = repository();
    initialize(directory.path());
    assert!(
        git_flow(
            directory.path(),
            &["feature", "start", "my-feature", "--no-fetch"]
        )
        .status
        .success()
    );

    let output = overview(directory.path());
    assert!(output.contains("* feature/my-feature (feature)"));
}

// Existing git-flow-avh settings are imported for reads even before an
// explicit migration, keeping overview useful during an upgrade.
#[test]
fn reads_existing_avh_configuration() {
    let directory = repository();
    for (key, value) in [
        ("gitflow.branch.master", "main"),
        ("gitflow.branch.develop", "develop"),
        ("gitflow.prefix.feature", "feature/"),
        ("gitflow.prefix.bugfix", "bugfix/"),
        ("gitflow.prefix.release", "release/"),
        ("gitflow.prefix.hotfix", "hotfix/"),
        ("gitflow.prefix.support", "support/"),
        ("gitflow.prefix.versiontag", "v"),
    ] {
        set_config(directory.path(), key, value);
    }
    create_branch(directory.path(), "develop", "main");
    create_branch(directory.path(), "feature/test-feature", "develop");

    let output = overview(directory.path());
    assert!(output.contains("develop → main [auto-update]"));
    for prefix in ["feature/", "bugfix/", "release/", "hotfix/", "support/"] {
        assert!(output.contains(&format!("{prefix}*:")));
    }
    assert!(output.contains("* feature/test-feature (feature)"));
}

// Topic types are rendered in a stable alphabetical order, avoiding
// nondeterministic reports from hash-map iteration.
#[test]
fn sorts_topic_type_sections() {
    let directory = repository();
    initialize(directory.path());

    let output = overview(directory.path());
    let headers: Vec<_> = output.lines().filter(|line| line.ends_with("*:")).collect();
    assert_eq!(
        headers,
        [
            "bugfix/*:",
            "feature/*:",
            "hotfix/*:",
            "release/*:",
            "support/*:"
        ]
    );
}

// Base branch sections are sorted independently by role so repeated reports
// stay deterministic even when users add more roots and children.
#[test]
fn sorts_root_and_child_base_branches() {
    let directory = repository();
    initialize(directory.path());
    create_branch(directory.path(), "archive", "main");
    set_config(directory.path(), "gitflow.branch.archive.type", "base");
    create_branch(directory.path(), "staging", "main");
    set_config(directory.path(), "gitflow.branch.staging.type", "base");
    set_config(directory.path(), "gitflow.branch.staging.parent", "main");

    let output = overview(directory.path());
    let roots: Vec<_> = output
        .lines()
        .filter(|line| line.ends_with("(root)"))
        .collect();
    let children: Vec<_> = output.lines().filter(|line| line.contains('→')).collect();
    assert_eq!(roots, ["  archive (root)", "  main (root)"]);
    assert_eq!(
        children,
        ["  develop → main [auto-update]", "  staging → main"]
    );
}

// If configured prefixes overlap, the first matching type in sorted type-name
// order wins, making active-branch labeling reproducible across runs.
#[test]
fn chooses_the_sorted_type_for_overlapping_prefixes() {
    let directory = repository();
    initialize(directory.path());
    for (key, value) in [
        ("gitflow.branch.exp.type", "topic"),
        ("gitflow.branch.exp.parent", "develop"),
        ("gitflow.branch.exp.prefix", "feature/exp/"),
    ] {
        set_config(directory.path(), key, value);
    }
    create_branch(directory.path(), "feature/exp/trial", "develop");

    let output = overview(directory.path());
    assert!(output.contains("* feature/exp/trial (exp)"));
    assert!(!output.contains("* feature/exp/trial (feature)"));
}
