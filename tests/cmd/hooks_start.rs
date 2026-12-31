use super::{
    hooks_support::install_hook,
    support::{branch_exists, git, git_flow, initialize, repository},
};

// A nonzero pre-start hook blocks branch creation, preserving the hook's role
// as a policy gate before start changes repository state.
#[test]
fn pre_start_hook_can_block_topic_creation() {
    let directory = repository();
    initialize(directory.path());
    install_hook(
        directory.path(),
        "pre-flow-feature-start",
        "#!/bin/sh\nprintf 'pre-hook blocked start\\n' >&2\nexit 1\n",
    );

    let start = git_flow(
        directory.path(),
        &["feature", "start", "blocked", "--no-fetch"],
    );
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&start.stdout),
        String::from_utf8_lossy(&start.stderr)
    );

    assert!(!start.status.success());
    assert!(output.contains("pre-hook"), "{output}");
    assert!(!branch_exists(directory.path(), "feature/blocked"));
}

// Successful start hooks receive the stable environment and positional
// contract, allowing existing git-flow scripts to inspect the resolved branch
// name, type, origin, and base before or after branch creation.
#[test]
fn start_hooks_receive_branch_context_and_compatibility_arguments() {
    let directory = repository();
    initialize(directory.path());
    let marker = directory.path().join("hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-feature-start",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'BRANCH_TYPE=%s\\n' \"$BRANCH_TYPE\"\nprintf 'BASE_BRANCH=%s\\n' \"$BASE_BRANCH\"\nprintf 'ORIGIN=%s\\n' \"$ORIGIN\"\nprintf 'EXIT_CODE=%s\\n' \"$EXIT_CODE\"\nprintf 'ARG1=%s\\n' \"$1\"\nprintf 'ARG2=%s\\n' \"$2\"\nprintf 'ARG3=%s\\n' \"$3\"\nprintf 'ARG4=%s\\n' \"$4\"\nprintf 'ARG_COUNT=%s\\n' \"$#\"\n}} > \"{}\"\n",
            marker.display()
        ),
    );

    let start = git_flow(
        directory.path(),
        &["feature", "start", "hooked", "--no-fetch"],
    );
    assert!(
        start.status.success(),
        "topic start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    let context = std::fs::read_to_string(marker).expect("read post-start hook context");

    for expected in [
        "BRANCH=feature/hooked",
        "BRANCH_NAME=hooked",
        "BRANCH_TYPE=feature",
        "BASE_BRANCH=develop",
        "ORIGIN=origin",
        "EXIT_CODE=0",
        "ARG1=hooked",
        "ARG2=origin",
        "ARG3=feature/hooked",
        "ARG4=develop",
        "ARG_COUNT=4",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
    assert!(branch_exists(directory.path(), "feature/hooked"));
}

// A release version filter transforms the supplied name before the branch ref
// is chosen, so downstream start behavior uses the filtered identity.
#[test]
fn start_version_filter_changes_the_created_branch_name() {
    let directory = repository();
    initialize(directory.path());
    let marker = directory.path().join("filter-hook-context.txt");
    install_hook(
        directory.path(),
        "filter-flow-release-start-version",
        "#!/bin/sh\nprintf 'v%s\\n' \"$1\"\n",
    );
    install_hook(
        directory.path(),
        "post-flow-release-start",
        &format!(
            "#!/bin/sh\nprintf 'VERSION=%s\\n' \"$VERSION\" > \"{}\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\" >> \"{}\"\n",
            marker.display(),
            marker.display()
        ),
    );

    let start = git_flow(
        directory.path(),
        &["release", "start", "1.2.3", "--no-fetch"],
    );
    let output = String::from_utf8_lossy(&start.stdout);

    assert!(
        start.status.success(),
        "filtered release start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(output.contains("Version filter changed '1.2.3' to 'v1.2.3'"));
    assert!(branch_exists(directory.path(), "release/v1.2.3"));
    assert!(!branch_exists(directory.path(), "release/1.2.3"));
    let context = std::fs::read_to_string(marker).expect("read filter hook context");
    assert!(context.contains("VERSION=v1.2.3"), "{context}");
    assert!(context.contains("BRANCH_NAME=v1.2.3"), "{context}");
}

// With no positional version, the release filter may supply the missing
// identity; without such output the existing empty-name validation still
// applies.
#[test]
fn start_version_filter_can_derive_an_omitted_branch_name() {
    let directory = repository();
    initialize(directory.path());
    install_hook(
        directory.path(),
        "filter-flow-release-start-version",
        "#!/bin/sh\nif [ -z \"$1\" ]; then printf '1.4.0\\n'; fi\n",
    );

    let start = git_flow(directory.path(), &["release", "start", "--no-fetch"]);
    let output = String::from_utf8_lossy(&start.stdout);

    assert!(
        start.status.success(),
        "filter-derived start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(output.contains("Version filter derived name '1.4.0'"));
    assert!(branch_exists(directory.path(), "release/1.4.0"));
}

// A successful filter with no output cannot invent a release name; the normal
// empty-name validation must still run and leave branch refs untouched.
#[test]
fn empty_version_filter_output_keeps_empty_name_validation() {
    let directory = repository();
    initialize(directory.path());
    install_hook(
        directory.path(),
        "filter-flow-release-start-version",
        "#!/bin/sh\nexit 0\n",
    );

    let start = git_flow(directory.path(), &["release", "start", "--no-fetch"]);

    assert_eq!(start.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&start.stderr).contains("branch name cannot be empty"));
    assert!(!branch_exists(directory.path(), "release/"));
}

// A failing version filter is an execution error, not the empty-name fallback,
// and no topic ref is created when the requested identity cannot be resolved.
#[test]
fn failing_version_filter_reports_hook_failure_without_creating_a_branch() {
    let directory = repository();
    initialize(directory.path());
    install_hook(
        directory.path(),
        "filter-flow-release-start-version",
        "#!/bin/sh\nprintf 'filter boom\\n' >&2\nexit 1\n",
    );

    let start = git_flow(directory.path(), &["release", "start", "--no-fetch"]);
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&start.stdout),
        String::from_utf8_lossy(&start.stderr)
    );

    assert_eq!(start.status.code(), Some(3));
    assert!(output.contains("version filter"), "{output}");
    assert!(!output.contains("branch name cannot be empty"), "{output}");
    assert!(!branch_exists(directory.path(), "release/"));
}

// Version filters are generic across topic types; an explicit hotfix version
// must be transformed before its branch is created from the production base.
#[test]
fn hotfix_version_filter_changes_the_created_branch_name() {
    let directory = repository();
    initialize(directory.path());
    install_hook(
        directory.path(),
        "filter-flow-hotfix-start-version",
        "#!/bin/sh\nprintf 'hotfix-%s\\n' \"$1\"\n",
    );

    let start = git_flow(
        directory.path(),
        &["hotfix", "start", "1.0.1", "--no-fetch"],
    );
    let output = String::from_utf8_lossy(&start.stdout);

    assert!(
        start.status.success(),
        "filtered hotfix start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(output.contains("Version filter changed '1.0.1' to 'hotfix-1.0.1'"));
    assert!(branch_exists(directory.path(), "hotfix/hotfix-1.0.1"));
    assert!(!branch_exists(directory.path(), "hotfix/1.0.1"));
}

// Configured branch types use their own hook names and resolved parent, so
// custom prefixes remain compatible with the same lifecycle hooks as defaults.
#[test]
fn custom_branch_type_hook_receives_its_configured_context() {
    let directory = repository();
    initialize(directory.path());
    git(
        directory.path(),
        &["config", "gitflow.branch.support.prefix", "sup/"],
    );
    git(
        directory.path(),
        &["config", "gitflow.branch.support.parent", "main"],
    );
    let marker = directory.path().join("custom-hook-context.txt");
    install_hook(
        directory.path(),
        "post-flow-support-start",
        &format!(
            "#!/bin/sh\n{{\nprintf 'BRANCH=%s\\n' \"$BRANCH\"\nprintf 'BRANCH_NAME=%s\\n' \"$BRANCH_NAME\"\nprintf 'BRANCH_TYPE=%s\\n' \"$BRANCH_TYPE\"\nprintf 'BASE_BRANCH=%s\\n' \"$BASE_BRANCH\"\n}} > \"{}\"\n",
            marker.display()
        ),
    );

    let start = git_flow(
        directory.path(),
        &["support", "start", "lts-1.0", "--no-fetch"],
    );

    assert!(
        start.status.success(),
        "custom branch start failed: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    assert!(branch_exists(directory.path(), "sup/lts-1.0"));
    let context = std::fs::read_to_string(marker).expect("read custom hook context");
    for expected in [
        "BRANCH=sup/lts-1.0",
        "BRANCH_NAME=lts-1.0",
        "BRANCH_TYPE=support",
        "BASE_BRANCH=main",
    ] {
        assert!(
            context.contains(expected),
            "missing {expected:?}: {context}"
        );
    }
}
