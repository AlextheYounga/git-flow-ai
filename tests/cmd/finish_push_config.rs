use super::{
    finish_push_support::{
        branch_matches_remote, commits_ahead_of_remote, create_topic_commit, remote_tag_exists,
        setup_avh_remote, setup_classic_with_remote, setup_single_track_with_remote,
        setup_single_track_without_remote,
    },
    integrate_support::output_text,
    support::{git, git_flow},
};

const PUSH_HEADER: &str = "Pushing to remote 'origin'...";
const DEVELOP_PUSH: &str = "  develop -> origin/develop";

// Per-branch config controls branch pushes, `pushtag` overrides the derived
// tag default, and an explicit CLI tag flag can re-enable a suppressed tag
// without implying branch publication.
#[test]
fn push_configuration_and_cli_overrides_are_resolved_independently() {
    let (inherited_tag, _remote) = setup_classic_with_remote();
    git(
        inherited_tag.path(),
        &["config", "gitflow.release.finish.push", "true"],
    );
    create_topic_commit(
        inherited_tag.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let inherited = git_flow(
        inherited_tag.path(),
        &["release", "finish", "1.0.0", "--no-fetch"],
    );
    assert!(
        inherited.status.success(),
        "config-derived branch and tag push failed: {}",
        output_text(&inherited)
    );
    assert!(branch_matches_remote(inherited_tag.path(), "main"));
    assert!(branch_matches_remote(inherited_tag.path(), "develop"));
    assert!(remote_tag_exists(inherited_tag.path(), "1.0.0"));

    let (configured, _remote) = setup_classic_with_remote();
    git(
        configured.path(),
        &["config", "gitflow.release.finish.push", "true"],
    );
    git(
        configured.path(),
        &["config", "gitflow.release.finish.pushtag", "false"],
    );
    create_topic_commit(
        configured.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let configured_push = git_flow(
        configured.path(),
        &["release", "finish", "1.0.0", "--no-fetch"],
    );
    assert!(
        configured_push.status.success(),
        "configured push failed: {}",
        output_text(&configured_push)
    );
    assert!(branch_matches_remote(configured.path(), "main"));
    assert!(branch_matches_remote(configured.path(), "develop"));
    assert!(!remote_tag_exists(configured.path(), "1.0.0"));

    let (tag_override, _remote) = setup_classic_with_remote();
    git(
        tag_override.path(),
        &["config", "gitflow.release.finish.pushtag", "false"],
    );
    create_topic_commit(
        tag_override.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let pushed_tag = git_flow(
        tag_override.path(),
        &["release", "finish", "1.0.0", "--pushtag", "--no-fetch"],
    );
    assert!(
        pushed_tag.status.success(),
        "tag override failed: {}",
        output_text(&pushed_tag)
    );
    assert!(remote_tag_exists(tag_override.path(), "1.0.0"));
    assert!(commits_ahead_of_remote(tag_override.path(), "main") > 0);
    assert!(commits_ahead_of_remote(tag_override.path(), "develop") > 0);

    let (tag_config, _remote) = setup_classic_with_remote();
    git(
        tag_config.path(),
        &["config", "gitflow.release.finish.pushtag", "yes"],
    );
    create_topic_commit(
        tag_config.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let config_tag_only = git_flow(
        tag_config.path(),
        &["release", "finish", "1.0.0", "--no-fetch"],
    );
    assert!(
        config_tag_only.status.success(),
        "tag-only configuration failed: {}",
        output_text(&config_tag_only)
    );
    assert!(remote_tag_exists(tag_config.path(), "1.0.0"));
    assert!(commits_ahead_of_remote(tag_config.path(), "main") > 0);
    assert!(commits_ahead_of_remote(tag_config.path(), "develop") > 0);

    let (no_push, _remote) = setup_classic_with_remote();
    git(
        no_push.path(),
        &["config", "gitflow.release.finish.push", "true"],
    );
    create_topic_commit(
        no_push.path(),
        "release",
        "1.0.0",
        "release.txt",
        "release content\n",
    );
    let suppressed = git_flow(
        no_push.path(),
        &["release", "finish", "1.0.0", "--no-push", "--no-fetch"],
    );
    assert!(
        suppressed.status.success(),
        "no-push override failed: {}",
        output_text(&suppressed)
    );
    assert!(commits_ahead_of_remote(no_push.path(), "main") > 0);
    assert!(commits_ahead_of_remote(no_push.path(), "develop") > 0);
    assert!(!remote_tag_exists(no_push.path(), "1.0.0"));
}

// Git's accepted boolean spellings drive the configured push default, and
// branch-type-specific settings do not leak from feature to hotfix finishes.
#[test]
fn push_config_boolean_spellings_and_branch_types_are_independent() {
    for (value, expected_push) in [("yes", true), ("false", false), ("off", false)] {
        let (directory, _remote) = setup_single_track_with_remote();
        git(
            directory.path(),
            &["config", "gitflow.feature.finish.push", value],
        );
        create_topic_commit(
            directory.path(),
            "feature",
            "login",
            "login.txt",
            "login content\n",
        );
        let finished = git_flow(
            directory.path(),
            &["feature", "finish", "login", "--no-fetch"],
        );
        assert!(
            finished.status.success(),
            "finish with push={value} failed: {}",
            output_text(&finished)
        );
        assert_eq!(
            commits_ahead_of_remote(directory.path(), "main") == 0,
            expected_push,
            "unexpected remote state for push={value}"
        );
    }

    let (directory, _remote) = setup_classic_with_remote();
    git(
        directory.path(),
        &["config", "gitflow.feature.finish.push", "true"],
    );
    git(
        directory.path(),
        &["config", "gitflow.hotfix.finish.push", "false"],
    );
    create_topic_commit(
        directory.path(),
        "feature",
        "configured",
        "feature.txt",
        "feature content\n",
    );
    let feature = git_flow(
        directory.path(),
        &["feature", "finish", "configured", "--no-fetch"],
    );
    assert!(
        feature.status.success(),
        "configured feature finish failed: {}",
        output_text(&feature)
    );
    assert!(branch_matches_remote(directory.path(), "develop"));

    create_topic_commit(
        directory.path(),
        "hotfix",
        "1.0.1",
        "hotfix.txt",
        "hotfix content\n",
    );
    let hotfix = git_flow(
        directory.path(),
        &["hotfix", "finish", "1.0.1", "--no-fetch"],
    );
    assert!(
        hotfix.status.success(),
        "configured hotfix finish failed: {}",
        output_text(&hotfix)
    );
    assert!(commits_ahead_of_remote(directory.path(), "main") > 0);
    assert!(commits_ahead_of_remote(directory.path(), "develop") > 0);
    assert!(!remote_tag_exists(directory.path(), "1.0.1"));
    assert!(!output_text(&hotfix).contains(PUSH_HEADER));
}

// A requested push without a configured remote is a successful local finish
// with an explanatory note, not a failed integration or a missing branch.
#[test]
fn push_without_remote_is_skipped_after_local_finish() {
    let directory = setup_single_track_without_remote();
    create_topic_commit(
        directory.path(),
        "feature",
        "login",
        "login.txt",
        "login content\n",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "login", "--push", "--no-fetch"],
    );
    let output = output_text(&finished);

    assert!(
        finished.status.success(),
        "local finish should survive a missing remote: {output}"
    );
    assert!(output.contains("skipping push"));
    assert!(
        git(directory.path(), &["show", "main:login.txt"])
            .status
            .success()
    );
    assert!(!output.contains("Error:"));
}

// Imported git-flow-avh configuration still provides the per-topic push key,
// so the option behaves identically without a gitflow.version marker.
#[test]
fn avh_style_configuration_enables_finish_push() {
    let (directory, _remote) = setup_avh_remote();
    git(
        directory.path(),
        &["config", "gitflow.feature.finish.push", "true"],
    );
    create_topic_commit(
        directory.path(),
        "feature",
        "login",
        "login.txt",
        "login content\n",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "login", "--no-fetch"],
    );
    assert!(
        finished.status.success(),
        "AVH-style finish failed: {}",
        output_text(&finished)
    );
    assert!(branch_matches_remote(directory.path(), "develop"));
    assert!(output_text(&finished).contains(DEVELOP_PUSH));
}
