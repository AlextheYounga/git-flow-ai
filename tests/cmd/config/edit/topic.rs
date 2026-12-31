use super::super::support::{
    committed_repository, run_git, run_git_flow, run_git_flow_with_global_config,
    run_git_with_global_config,
};

// Topic edits distinguish an explicit true/false tag request from omission.
// Prefix changes must leave the previous tag policy intact, while an explicit
// flag changes it; this protects workflow finish behavior from accidental
// boolean resets during unrelated edits.
#[test]
fn edits_topic_prefix_and_explicit_or_omitted_tag_values() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let prefix = run_git_flow(
        directory.path(),
        &["config", "edit", "topic", "release", "--prefix=rel/"],
    );
    assert!(prefix.status.success());
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--local",
                    "--get",
                    "gitflow.branch.release.prefix"
                ]
            )
            .stdout
        )
        .trim(),
        "rel/"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.branch.release.tag"]
            )
            .stdout
        )
        .trim(),
        "true"
    );

    let disabled = run_git_flow(
        directory.path(),
        &["config", "edit", "topic", "release", "--tag=false"],
    );
    assert!(disabled.status.success());
    let enabled = run_git_flow(
        directory.path(),
        &["config", "edit", "topic", "feature", "--tag=true"],
    );
    assert!(enabled.status.success());
    let bare_flag = run_git_flow(
        directory.path(),
        &["config", "edit", "topic", "feature", "--tag"],
    );
    assert!(bare_flag.status.success());
    for (branch, expected) in [("release", "false"), ("feature", "true")] {
        let key = format!("gitflow.branch.{branch}.tag");
        assert_eq!(
            String::from_utf8_lossy(
                &run_git(directory.path(), &["config", "--local", "--get", &key]).stdout
            )
            .trim(),
            expected
        );
    }
}

// Saving one topic edit rewrites structured configuration for every branch.
// Unrelated base and topic tag values therefore must survive the save, or
// finish commands could silently change their tagging policy.
#[test]
fn preserves_other_branch_tag_settings_during_topic_edit() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let edited = run_git_flow(
        directory.path(),
        &["config", "edit", "topic", "feature", "--prefix=feat/"],
    );
    assert!(edited.status.success());
    for (branch, expected) in [
        ("release", "true"),
        ("hotfix", "true"),
        ("feature", "false"),
        ("main", "false"),
        ("develop", "false"),
    ] {
        let key = format!("gitflow.branch.{branch}.tag");
        assert_eq!(
            String::from_utf8_lossy(
                &run_git(directory.path(), &["config", "--local", "--get", &key]).stdout
            )
            .trim(),
            expected,
            "{key}"
        );
    }
}

// A local false value must override the same key inherited from global Git
// config. This matters when users disable tagging for one repository without
// changing a machine-wide true default.
#[test]
fn explicit_local_false_shadows_global_true_tag_setting() {
    let directory = committed_repository();
    let global_directory = tempfile::tempdir().expect("create isolated global config directory");
    let global_config = global_directory.path().join("config");
    let init =
        run_git_flow_with_global_config(directory.path(), &["init", "--defaults"], &global_config);
    assert!(init.status.success());
    let unset = run_git_with_global_config(
        directory.path(),
        &["config", "--local", "--unset", "gitflow.branch.release.tag"],
        &global_config,
    );
    assert!(unset.status.success());
    let set = run_git_with_global_config(
        directory.path(),
        &["config", "--global", "gitflow.branch.release.tag", "true"],
        &global_config,
    );
    assert!(set.status.success());

    let edited = run_git_flow_with_global_config(
        directory.path(),
        &["config", "edit", "topic", "release", "--tag=false"],
        &global_config,
    );
    assert!(
        edited.status.success(),
        "local tag edit failed: {}",
        String::from_utf8_lossy(&edited.stderr)
    );
    for args in [
        vec!["config", "--local", "--get", "gitflow.branch.release.tag"],
        vec!["config", "--get", "gitflow.branch.release.tag"],
    ] {
        assert_eq!(
            String::from_utf8_lossy(
                &run_git_with_global_config(directory.path(), &args, &global_config).stdout
            )
            .trim(),
            "false"
        );
    }
}

// Topic edits require a topic definition, not merely a known branch name. The
// product reports the existing type instead of mutating a base branch through
// the wrong command family.
