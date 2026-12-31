use super::{
    integrate_support::{branch_tip, commit_on, output_text, setup},
    support::{branch_exists, git, git_flow},
};

// `--force` lets a custom-named branch follow the selected topic type's finish
// lifecycle; the parent receives its content and the temporary source ref is
// removed, matching the command's configured integration contract.
#[test]
fn force_finishes_and_deletes_nonstandard_feature_branch() {
    let directory = setup();
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["checkout", "-b", "custom/my-branch"]);
    let topic_tip = commit_on(
        directory.path(),
        "custom/my-branch",
        "custom.txt",
        "custom feature\n",
        "Add custom feature",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "-f", "custom/my-branch", "--no-fetch"],
    );

    assert!(
        finished.status.success(),
        "forced custom finish failed: {}",
        output_text(&finished)
    );
    assert_eq!(branch_tip(directory.path(), "develop"), topic_tip);
    assert!(!branch_exists(directory.path(), "custom/my-branch"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "develop"
    );
}

// Without `--force`, a custom branch requires explicit confirmation. A
// non-interactive invocation supplies no approval, so it must cancel before
// changing refs or moving the user's checkout.
#[test]
fn nonstandard_finish_without_confirmation_preserves_branch_and_checkout() {
    let directory = setup();
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["checkout", "-b", "custom/my-branch"]);
    commit_on(
        directory.path(),
        "custom/my-branch",
        "custom.txt",
        "custom feature\n",
        "Add custom feature",
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "custom/my-branch", "--no-fetch"],
    );

    assert!(
        !finished.status.success(),
        "finish without confirmation unexpectedly succeeded: {}",
        output_text(&finished)
    );
    assert!(branch_exists(directory.path(), "custom/my-branch"));
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        "custom/my-branch"
    );
}

// A forced custom release still uses the final path segment as its version:
// the release content reaches the production parent and the expected tag is
// created before the custom branch is removed.
#[test]
fn force_finishes_nonstandard_release_with_tag_from_final_path_segment() {
    let directory = setup();
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["checkout", "-b", "custom/my-release"]);
    commit_on(
        directory.path(),
        "custom/my-release",
        "release.txt",
        "custom release\n",
        "Add custom release",
    );

    let finished = git_flow(
        directory.path(),
        &["release", "finish", "-f", "custom/my-release", "--no-fetch"],
    );

    assert!(
        finished.status.success(),
        "forced custom release finish failed: {}",
        output_text(&finished)
    );
    assert!(
        git(directory.path(), &["show", "main:release.txt"])
            .status
            .success()
    );
    assert!(
        String::from_utf8_lossy(&git(directory.path(), &["tag", "--list", "my-release"]).stdout)
            .contains("my-release")
    );
    assert!(!branch_exists(directory.path(), "custom/my-release"));
}
