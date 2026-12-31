use std::path::Path;

use super::{
    finish_push_support::create_topic_commit,
    integrate_support::{branch_tip, output_text, setup, tag_message},
    support::{branch_exists, git, git_flow},
};

fn install_hook(directory: &Path, name: &str, script: &str) {
    let hooks = directory.join(".git/hooks");
    std::fs::create_dir_all(&hooks).expect("create repository hooks directory");
    let path = hooks.join(name);
    std::fs::write(&path, script).expect("write hook script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = std::fs::metadata(&path)
            .expect("read hook metadata")
            .permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).expect("make hook executable");
    }
}

// A failing pre-finish hook blocks integration and cleanup, leaving the topic
// branch available for the user to fix the condition and retry.
#[test]
fn pre_finish_hook_can_block_branch_completion() {
    let directory = setup();
    create_topic_commit(
        directory.path(),
        "feature",
        "blocked-finish",
        "finish.txt",
        "finish content\n",
    );
    let parent_tip = branch_tip(directory.path(), "develop");
    install_hook(
        directory.path(),
        "pre-flow-feature-finish",
        "#!/bin/sh\nprintf 'finish policy blocked\\n' >&2\nexit 1\n",
    );

    let finished = git_flow(
        directory.path(),
        &[
            "feature",
            "finish",
            "blocked-finish",
            "--notag",
            "--no-fetch",
        ],
    );
    let output = output_text(&finished);

    assert!(!finished.status.success());
    assert!(output.contains("pre-hook"), "{output}");
    assert!(branch_exists(directory.path(), "feature/blocked-finish"));
    assert_eq!(branch_tip(directory.path(), "develop"), parent_tip);
}

// The finish post-hook runs only after successful integration and receives the
// resolved branch context plus compatibility arguments; its failure is
// advisory and cannot turn a completed merge into a failed finish.
#[test]
fn post_finish_hook_receives_context_after_successful_completion() {
    let directory = setup();
    create_topic_commit(
        directory.path(),
        "feature",
        "post-finish",
        "post-finish.txt",
        "finished content\n",
    );
    let marker = directory.path().join("finish-hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-feature-finish",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'BRANCH_TYPE=%s\\n' \"$BRANCH_TYPE\"\nprintf 'BASE_BRANCH=%s\\n' \"$BASE_BRANCH\"\nprintf 'EXIT_CODE=%s\\n' \"$EXIT_CODE\"\nprintf 'ARG1=%s\\n' \"$1\"\nprintf 'ARG2=%s\\n' \"$2\"\nprintf 'ARG3=%s\\n' \"$3\"\nprintf 'ARG_COUNT=%s\\n' \"$#\"\n}} > \"{}\"\nexit 1\n",
            marker.display()
        ),
    );

    let finished = git_flow(
        directory.path(),
        &["feature", "finish", "post-finish", "--notag", "--no-fetch"],
    );
    let output = output_text(&finished);

    assert!(
        finished.status.success(),
        "finish failed after post-hook: {output}"
    );
    let context = std::fs::read_to_string(marker).expect("read finish hook context");
    for expected in [
        "BRANCH=feature/post-finish",
        "BRANCH_NAME=post-finish",
        "BRANCH_TYPE=feature",
        "BASE_BRANCH=develop",
        "EXIT_CODE=0",
        "ARG1=post-finish",
        "ARG2=origin",
        "ARG3=feature/post-finish",
        "ARG_COUNT=3",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
    assert!(!branch_exists(directory.path(), "feature/post-finish"));
    assert!(
        git(directory.path(), &["show", "develop:post-finish.txt"])
            .status
            .success()
    );
}

// Release finish filters the tag message after resolving its version, so the
// annotated tag carries the transformed message rather than the default text.
#[test]
fn finish_tag_message_filter_changes_the_created_tag() {
    let directory = setup();
    create_topic_commit(
        directory.path(),
        "release",
        "3.0.0",
        "release.txt",
        "release content\n",
    );
    install_hook(
        directory.path(),
        "filter-flow-release-finish-tag-message",
        "#!/bin/sh\nprintf 'Custom Release: %s - Modified by filter\\n' \"$1\"\n",
    );

    let finished = git_flow(
        directory.path(),
        &["release", "finish", "3.0.0", "--no-fetch"],
    );
    let output = output_text(&finished);

    assert!(finished.status.success(), "release finish failed: {output}");
    assert!(output.contains("Tag message filter modified the message"));
    let message = tag_message(directory.path(), "3.0.0");
    assert!(message.contains("Custom Release: 3.0.0"), "{message}");
    assert!(message.contains("Modified by filter"), "{message}");
}
