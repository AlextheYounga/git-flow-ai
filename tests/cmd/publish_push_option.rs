use std::path::Path;

use super::support::{git, git_flow, repository_with_remote};

fn install_push_option_hook(remote_directory: &Path) {
    git(
        remote_directory,
        &["config", "receive.advertisePushOptions", "true"],
    );
    let hooks = remote_directory.join("hooks");
    std::fs::create_dir_all(&hooks).expect("create remote hooks directory");
    let hook = hooks.join("pre-receive");
    std::fs::write(
        &hook,
        "#!/bin/sh\n\
         count=${GIT_PUSH_OPTION_COUNT:-0}\n\
         printf '%s\\n' \"$count\" > \"$GIT_DIR/push-options-received\"\n\
         index=0\n\
         while [ \"$index\" -lt \"$count\" ]; do\n\
           eval \"option=\\$GIT_PUSH_OPTION_$index\"\n\
           printf '%s\\n' \"$option\" >> \"$GIT_DIR/push-options-received\"\n\
           index=$((index + 1))\n\
         done\n\
         cat\n",
    )
    .expect("write remote pre-receive hook");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
            .expect("make remote hook executable");
    }
}

fn received_options(remote_directory: &Path) -> Vec<String> {
    let path = remote_directory.join("push-options-received");
    let Ok(contents) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    contents.lines().map(str::to_owned).collect()
}

fn publish_with_options(
    remote_name: &str,
    name: &str,
    extra_args: &[&str],
) -> (tempfile::TempDir, tempfile::TempDir, std::process::Output) {
    let (directory, remote) = repository_with_remote(remote_name);
    install_push_option_hook(remote.path());
    let start = git_flow(directory.path(), &["feature", "start", name, "--no-fetch"]);
    assert!(start.status.success());
    let mut args = vec!["feature", "publish", name];
    args.extend_from_slice(extra_args);
    let publish = git_flow(directory.path(), &args);
    (directory, remote, publish)
}

// One CLI push-option must reach the receiving hook, proving the publish
// command transmits the option rather than merely accepting the flag.
#[test]
fn sends_a_cli_push_option_to_the_remote() {
    let (_directory, remote, publish) =
        publish_with_options("origin", "single-option", &["--push-option", "ci.skip"]);
    assert!(publish.status.success());
    assert_eq!(received_options(remote.path()), ["1", "ci.skip"]);
}

// Repeated short-form options retain their order when passed to Git because
// servers may interpret the sequence as an ordered set of instructions.
#[test]
fn sends_multiple_cli_push_options_in_order() {
    let (_directory, remote, publish) = publish_with_options(
        "origin",
        "multiple-options",
        &["-o", "ci.skip", "-o", "merge_request.create"],
    );
    assert!(publish.status.success());
    assert_eq!(
        received_options(remote.path()),
        ["2", "ci.skip", "merge_request.create"]
    );
}

// Multi-valued Git configuration supplies defaults for publish options and
// preserves their stored order at the remote boundary.
#[test]
fn sends_configured_push_options_in_order() {
    let (directory, remote) = repository_with_remote("origin");
    install_push_option_hook(remote.path());
    git(
        directory.path(),
        &[
            "config",
            "--add",
            "gitflow.feature.publish.push-option",
            "ci.skip",
        ],
    );
    git(
        directory.path(),
        &[
            "config",
            "--add",
            "gitflow.feature.publish.push-option",
            "merge_request.create",
        ],
    );
    assert!(
        git_flow(
            directory.path(),
            &["feature", "start", "configured-options", "--no-fetch"]
        )
        .status
        .success()
    );

    let publish = git_flow(
        directory.path(),
        &["feature", "publish", "configured-options"],
    );
    assert!(publish.status.success());
    assert_eq!(
        received_options(remote.path()),
        ["2", "ci.skip", "merge_request.create"]
    );
}

// The explicit suppression flag disables both configured and command-line
// options, which lets a caller bypass server-specific defaults for one push.
#[test]
fn suppresses_configured_and_cli_push_options_when_requested() {
    let (directory, remote) = repository_with_remote("origin");
    install_push_option_hook(remote.path());
    git(
        directory.path(),
        &[
            "config",
            "--add",
            "gitflow.feature.publish.push-option",
            "ci.skip",
        ],
    );
    assert!(
        git_flow(
            directory.path(),
            &["feature", "start", "no-options", "--no-fetch"]
        )
        .status
        .success()
    );

    let publish = git_flow(
        directory.path(),
        &[
            "feature",
            "publish",
            "no-options",
            "--push-option",
            "merge_request.create",
            "--no-push-option",
        ],
    );
    assert!(publish.status.success());
    assert_eq!(received_options(remote.path()), ["0"]);
}

// Per-invocation options append after configured defaults so users can add a
// one-off option without replacing the team's shared publish policy.
#[test]
fn appends_cli_push_options_after_configured_defaults() {
    let (directory, remote) = repository_with_remote("origin");
    install_push_option_hook(remote.path());
    git(
        directory.path(),
        &[
            "config",
            "--add",
            "gitflow.feature.publish.push-option",
            "ci.skip",
        ],
    );
    assert!(
        git_flow(
            directory.path(),
            &["feature", "start", "combined-options", "--no-fetch"]
        )
        .status
        .success()
    );

    let publish = git_flow(
        directory.path(),
        &[
            "feature",
            "publish",
            "combined-options",
            "-o",
            "merge_request.create",
        ],
    );
    assert!(publish.status.success());
    assert_eq!(
        received_options(remote.path()),
        ["2", "ci.skip", "merge_request.create"]
    );
}

// Without configured defaults or explicit flags, publishing must not send
// synthetic push options to the receiving server.
#[test]
fn sends_no_push_options_when_none_are_configured_or_provided() {
    let (_directory, remote, publish) = publish_with_options("origin", "plain-publish", &[]);
    assert!(publish.status.success());
    assert_eq!(received_options(remote.path()), ["0"]);
}
