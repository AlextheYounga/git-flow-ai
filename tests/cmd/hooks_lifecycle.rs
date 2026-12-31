use super::{
    finish_push_support::{create_topic_commit, remote_branch_exists},
    hooks_support::install_hook,
    integrate_support::{branch_tip, commit_on, output_text, setup},
    support::{git, git_flow, repository_with_remote},
};

// Publish hooks run after branch and remote validation but before fetching or
// pushing, so a policy rejection cannot create a remote branch.
#[test]
fn pre_publish_hook_blocks_remote_branch_creation() {
    let (directory, _remote) = repository_with_remote("origin");
    create_topic_commit(
        directory.path(),
        "feature",
        "blocked-publish",
        "publish.txt",
        "publish content\n",
    );
    install_hook(
        directory.path(),
        "pre-flow-feature-publish",
        "#!/bin/sh\nprintf 'publish policy blocked\\n' >&2\nexit 1\n",
    );

    let published = git_flow(directory.path(), &["feature", "publish", "blocked-publish"]);
    let output = output_text(&published);

    assert!(!published.status.success());
    assert!(output.contains("pre-hook"), "{output}");
    assert!(
        !remote_branch_exists(directory.path(), "feature/blocked-publish"),
        "a rejected publish must not send the branch to origin"
    );
}

// Successful publish hooks receive the same branch context and three
// compatibility arguments as the other non-start topic actions.
#[test]
fn post_publish_hook_receives_branch_context_and_arguments() {
    let (directory, _remote) = repository_with_remote("origin");
    create_topic_commit(
        directory.path(),
        "feature",
        "published",
        "publish.txt",
        "publish content\n",
    );
    let marker = directory.path().join("publish-hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-feature-publish",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'BRANCH_TYPE=%s\\n' \"$BRANCH_TYPE\"\nprintf 'BASE_BRANCH=%s\\n' \"$BASE_BRANCH\"\nprintf 'ORIGIN=%s\\n' \"$ORIGIN\"\nprintf 'EXIT_CODE=%s\\n' \"$EXIT_CODE\"\nprintf 'ARG1=%s\\n' \"$1\"\nprintf 'ARG2=%s\\n' \"$2\"\nprintf 'ARG3=%s\\n' \"$3\"\nprintf 'ARG_COUNT=%s\\n' \"$#\"\n}} > \"{}\"\n",
            marker.display()
        ),
    );

    let published = git_flow(directory.path(), &["feature", "publish", "published"]);
    let output = output_text(&published);

    assert!(published.status.success(), "publish failed: {output}");
    assert!(remote_branch_exists(directory.path(), "feature/published"));
    let context = std::fs::read_to_string(marker).expect("read publish hook context");
    for expected in [
        "BRANCH=feature/published",
        "BRANCH_NAME=published",
        "BRANCH_TYPE=feature",
        "BASE_BRANCH=develop",
        "ORIGIN=origin",
        "EXIT_CODE=0",
        "ARG1=published",
        "ARG2=origin",
        "ARG3=feature/published",
        "ARG_COUNT=3",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
}

// A pre-track policy rejection happens before fetch and local tracking-branch
// creation, leaving the remote branch available but not checked out locally.
#[test]
fn pre_track_hook_blocks_local_branch_creation() {
    let (directory, _remote) = repository_with_remote("origin");
    create_topic_commit(
        directory.path(),
        "feature",
        "blocked-track",
        "track.txt",
        "track content\n",
    );
    let published = git_flow(directory.path(), &["feature", "publish", "blocked-track"]);
    assert!(
        published.status.success(),
        "fixture publish failed: {}",
        output_text(&published)
    );
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["branch", "-D", "feature/blocked-track"]);
    install_hook(
        directory.path(),
        "pre-flow-feature-track",
        "#!/bin/sh\nprintf 'track policy blocked\\n' >&2\nexit 1\n",
    );

    let tracked = git_flow(directory.path(), &["feature", "track", "blocked-track"]);
    let output = output_text(&tracked);

    assert!(!tracked.status.success());
    assert!(output.contains("pre-hook"), "{output}");
    assert!(!super::support::branch_exists(
        directory.path(),
        "feature/blocked-track"
    ));
}

// Post-track receives the requested short branch name and origin after Git has
// created a local branch with the matching upstream relationship.
#[test]
fn post_track_hook_runs_after_tracking_branch_creation() {
    let (directory, _remote) = repository_with_remote("origin");
    create_topic_commit(
        directory.path(),
        "feature",
        "tracked",
        "track.txt",
        "track content\n",
    );
    let published = git_flow(directory.path(), &["feature", "publish", "tracked"]);
    assert!(
        published.status.success(),
        "fixture publish failed: {}",
        output_text(&published)
    );
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["branch", "-D", "feature/tracked"]);
    let marker = directory.path().join("track-hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-feature-track",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'ORIGIN=%s\\n' \"$ORIGIN\"\nprintf 'EXIT_CODE=%s\\n' \"$EXIT_CODE\"\nprintf 'ARG_COUNT=%s\\n' \"$#\"\n}} > \"{}\"\n",
            marker.display()
        ),
    );

    let tracked = git_flow(directory.path(), &["feature", "track", "tracked"]);
    let output = output_text(&tracked);

    assert!(tracked.status.success(), "track failed: {output}");
    assert!(super::support::branch_exists(
        directory.path(),
        "feature/tracked"
    ));
    let context = std::fs::read_to_string(marker).expect("read track hook context");
    for expected in [
        "BRANCH=feature/tracked",
        "BRANCH_NAME=tracked",
        "ORIGIN=origin",
        "EXIT_CODE=0",
        "ARG_COUNT=3",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
}

// Delete hooks run before checkout, sync checks, or branch removal; a rejected
// delete leaves the target branch intact for a later retry.
#[test]
fn pre_delete_hook_blocks_branch_removal() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "blocked-delete", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "fixture start failed: {}",
        output_text(&started)
    );
    git(directory.path(), &["checkout", "develop"]);
    install_hook(
        directory.path(),
        "pre-flow-feature-delete",
        "#!/bin/sh\nprintf 'delete policy blocked\\n' >&2\nexit 1\n",
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "blocked-delete", "--no-fetch"],
    );
    let output = output_text(&deleted);

    assert!(!deleted.status.success());
    assert!(output.contains("pre-hook"), "{output}");
    assert!(super::support::branch_exists(
        directory.path(),
        "feature/blocked-delete"
    ));
}

// The delete post-hook runs after local cleanup, reports success, and retains
// the upstream positional convention for lifecycle actions with three args.
#[test]
fn post_delete_hook_runs_after_branch_removal() {
    let directory = setup();
    let started = git_flow(
        directory.path(),
        &["feature", "start", "deleted", "--no-fetch", "--no-note"],
    );
    assert!(
        started.status.success(),
        "fixture start failed: {}",
        output_text(&started)
    );
    git(directory.path(), &["checkout", "develop"]);
    let marker = directory.path().join("delete-hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-feature-delete",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'EXIT_CODE=%s\\n' \"$EXIT_CODE\"\nprintf 'ARG1=%s\\n' \"$1\"\nprintf 'ARG2=%s\\n' \"$2\"\nprintf 'ARG3=%s\\n' \"$3\"\nprintf 'ARG_COUNT=%s\\n' \"$#\"\n}} > \"{}\"\n",
            marker.display()
        ),
    );

    let deleted = git_flow(
        directory.path(),
        &["feature", "delete", "deleted", "--no-fetch"],
    );
    let output = output_text(&deleted);

    assert!(deleted.status.success(), "delete failed: {output}");
    assert!(!super::support::branch_exists(
        directory.path(),
        "feature/deleted"
    ));
    let context = std::fs::read_to_string(marker).expect("read delete hook context");
    for expected in [
        "BRANCH=feature/deleted",
        "BRANCH_NAME=deleted",
        "EXIT_CODE=0",
        "ARG1=deleted",
        "ARG2=origin",
        "ARG3=feature/deleted",
        "ARG_COUNT=3",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
}

// Update's pre-hook rejects the operation before Git switches branches or
// changes the topic tip, preserving the caller's repository state.
#[test]
fn pre_update_hook_blocks_parent_synchronization() {
    let directory = setup();
    let branch = "feature/update-blocked";
    let started = git_flow(
        directory.path(),
        &["feature", "start", "update-blocked", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "fixture start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        "feature/update-blocked",
        "feature.txt",
        "feature content\n",
        "Add feature content",
    );
    commit_on(
        directory.path(),
        "develop",
        "develop.txt",
        "develop content\n",
        "Add develop content",
    );
    git(directory.path(), &["checkout", branch]);
    let topic_tip = branch_tip(directory.path(), branch);
    install_hook(
        directory.path(),
        "pre-flow-feature-update",
        "#!/bin/sh\nprintf 'update policy blocked\\n' >&2\nexit 1\n",
    );

    let updated = git_flow(directory.path(), &["feature", "update", "update-blocked"]);
    let output = output_text(&updated);

    assert!(!updated.status.success());
    assert!(output.contains("pre-hook"), "{output}");
    assert_eq!(branch_tip(directory.path(), branch), topic_tip);
    assert_eq!(
        String::from_utf8_lossy(&git(directory.path(), &["branch", "--show-current"]).stdout)
            .trim(),
        branch
    );
}

// Top-level update detects the active topic and runs its hook around the real
// rebase, exposing the parent and four-argument extension contract on success.
#[test]
fn shorthand_update_hook_receives_context_after_synchronization() {
    let directory = setup();
    let branch = "feature/update-hook";
    let started = git_flow(
        directory.path(),
        &["feature", "start", "update-hook", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "fixture start failed: {}",
        output_text(&started)
    );
    commit_on(
        directory.path(),
        branch,
        "feature.txt",
        "feature content\n",
        "Add feature content",
    );
    commit_on(
        directory.path(),
        "develop",
        "develop.txt",
        "develop content\n",
        "Add develop content",
    );
    git(directory.path(), &["checkout", branch]);
    let marker = directory.path().join("update-hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-feature-update",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'BRANCH_TYPE=%s\\n' \"$BRANCH_TYPE\"\nprintf 'BASE_BRANCH=%s\\n' \"$BASE_BRANCH\"\nprintf 'EXIT_CODE=%s\\n' \"$EXIT_CODE\"\nprintf 'ARG1=%s\\n' \"$1\"\nprintf 'ARG2=%s\\n' \"$2\"\nprintf 'ARG3=%s\\n' \"$3\"\nprintf 'ARG4=%s\\n' \"$4\"\nprintf 'ARG_COUNT=%s\\n' \"$#\"\n}} > \"{}\"\n",
            marker.display()
        ),
    );

    let updated = git_flow(directory.path(), &["update"]);
    let output = output_text(&updated);

    assert!(updated.status.success(), "update failed: {output}");
    assert!(
        git(
            directory.path(),
            &["show", "feature/update-hook:develop.txt"]
        )
        .status
        .success()
    );
    let context = std::fs::read_to_string(marker).expect("read update hook context");
    for expected in [
        "BRANCH=feature/update-hook",
        "BRANCH_NAME=update-hook",
        "BRANCH_TYPE=feature",
        "BASE_BRANCH=develop",
        "EXIT_CODE=0",
        "ARG1=update-hook",
        "ARG2=origin",
        "ARG3=feature/update-hook",
        "ARG4=develop",
        "ARG_COUNT=4",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
}
