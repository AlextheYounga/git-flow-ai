use std::{fs, path::Path};

use super::{
    finish_push_support::{branch_matches_remote, remote_branch_exists, remote_tag_exists},
    integrate_support::{branch_tip, output_text, tag_exists, tag_is_annotated, tag_message},
    support::{branch_exists, git, git_flow, initialize, repository, repository_with_remote},
};

const PACKAGE_JSON: &str =
    "{\n  \"name\": \"example\",\n  \"version\": \"0.1.0\",\n  \"private\": true\n}\n";

fn current_branch(directory: &Path) -> String {
    String::from_utf8_lossy(&git(directory, &["branch", "--show-current"]).stdout)
        .trim()
        .to_owned()
}

fn git_show(directory: &Path, spec: &str) -> String {
    String::from_utf8_lossy(&git(directory, &["show", spec]).stdout).into_owned()
}

fn commit_package(directory: &Path, contents: &str) {
    fs::write(directory.join("package.json"), contents).expect("write package manifest");
    git(directory, &["add", "package.json"]);
    git(directory, &["commit", "-m", "chore: add package metadata"]);
}

fn setup_package_repo() -> tempfile::TempDir {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "develop"]);
    commit_package(directory.path(), PACKAGE_JSON);
    directory
}

fn setup_package_repo_with_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let (directory, remote) = repository_with_remote("origin");
    git(directory.path(), &["checkout", "develop"]);
    commit_package(directory.path(), PACKAGE_JSON);
    git(directory.path(), &["push", "origin", "develop"]);
    (directory, remote)
}

// Shipping a release from a clean release start branch updates the tracked
// package manifest, commits the bump, merges into the production branch,
// creates the annotated release tag, updates the child branch, and lands back
// on the start branch. Comparing the manifest text also protects JSON key
// order and trailing-newline preservation during the rewrite.
#[test]
fn ships_patch_release_end_to_end() {
    let directory = setup_package_repo();

    let shipped = git_flow(directory.path(), &["release", "ship", "--patch"]);
    let output = output_text(&shipped);
    assert!(shipped.status.success(), "release ship failed: {output}");

    assert!(!branch_exists(directory.path(), "release/0.1.1"));
    assert_eq!(current_branch(directory.path()), "develop");
    assert_eq!(
        branch_tip(directory.path(), "main"),
        branch_tip(directory.path(), "develop")
    );
    let expected =
        "{\n  \"name\": \"example\",\n  \"version\": \"0.1.1\",\n  \"private\": true\n}\n";
    assert_eq!(git_show(directory.path(), "main:package.json"), expected);
    assert_eq!(git_show(directory.path(), "develop:package.json"), expected);
    assert!(tag_exists(directory.path(), "0.1.1"));
    assert!(tag_is_annotated(directory.path(), "0.1.1"));
    assert!(tag_message(directory.path(), "0.1.1").contains("Release 0.1.1"));
    let main_log = git(directory.path(), &["log", "--format=%s", "main"]);
    assert!(String::from_utf8_lossy(&main_log.stdout).contains("build: bump version to 0.1.1"));
    assert!(output.contains("Successfully finished branch 'release/0.1.1'"));
}

// Projects without versioned manifests can still be released with an explicit
// version: the release branch is created and finished by tag without an empty
// version-bump commit.
#[test]
fn ships_explicit_version_without_manifest_changes() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "develop"]);

    let shipped = git_flow(directory.path(), &["release", "ship", "1.2.3"]);
    assert!(
        shipped.status.success(),
        "release ship failed: {}",
        output_text(&shipped)
    );

    assert!(!branch_exists(directory.path(), "release/1.2.3"));
    assert_eq!(current_branch(directory.path()), "develop");
    assert_eq!(
        branch_tip(directory.path(), "main"),
        branch_tip(directory.path(), "develop")
    );
    assert!(tag_exists(directory.path(), "1.2.3"));
    assert!(tag_is_annotated(directory.path(), "1.2.3"));
    assert!(!tag_message(directory.path(), "1.2.3").is_empty());
    let subjects = git(directory.path(), &["log", "--format=%s", "develop"]);
    assert!(!String::from_utf8_lossy(&subjects.stdout).contains("build: bump version to"));
}

// When no manifest provides a version, the bump flag derives the next version
// from the latest stable release tag reachable from HEAD, accepting the common
// `v` prefix on historical tags.
#[test]
fn infers_bump_version_from_release_tag_history() {
    let directory = repository();
    initialize(directory.path());
    git(directory.path(), &["checkout", "develop"]);
    git(directory.path(), &["tag", "v1.4.2"]);

    let shipped = git_flow(directory.path(), &["release", "ship", "--minor"]);
    assert!(
        shipped.status.success(),
        "release ship failed: {}",
        output_text(&shipped)
    );

    assert!(!branch_exists(directory.path(), "release/1.5.0"));
    assert_eq!(current_branch(directory.path()), "develop");
    assert!(tag_exists(directory.path(), "1.5.0"));
}

// Version selection is explicit: omitting it or combining bump flags is
// rejected before any branch, manifest, or tag changes.
#[test]
fn requires_exactly_one_version_choice() {
    let directory = setup_package_repo();

    for args in [
        vec!["release", "ship"],
        vec!["release", "ship", "--patch", "--minor"],
        vec!["release", "ship", "1.0.0", "--patch"],
    ] {
        let shipped = git_flow(directory.path(), &args);
        assert!(
            !shipped.status.success(),
            "expected failure for {args:?}: {}",
            output_text(&shipped)
        );
        assert_eq!(current_branch(directory.path()), "develop");
        assert!(!branch_exists(directory.path(), "release/0.1.1"));
        assert!(!tag_exists(directory.path(), "0.1.1"));
        assert_eq!(
            fs::read_to_string(directory.path().join("package.json")).unwrap(),
            PACKAGE_JSON
        );
    }
}

// The clean-tree guarantee includes untracked files, because the bump commit
// stages all changes after preflight and must not absorb unrelated scratch
// files.
#[test]
fn refuses_dirty_tree_before_mutating() {
    let directory = setup_package_repo();
    fs::write(directory.path().join("scratch.txt"), "local notes\n").expect("write scratch file");

    let shipped = git_flow(directory.path(), &["release", "ship", "--patch"]);
    let output = output_text(&shipped);
    assert!(!shipped.status.success());
    assert!(
        output.contains("the working tree must be clean before starting a release"),
        "unexpected error: {output}"
    );
    assert_eq!(current_branch(directory.path()), "develop");
    assert!(!branch_exists(directory.path(), "release/0.1.1"));
    assert!(!tag_exists(directory.path(), "0.1.1"));
    assert_eq!(
        fs::read_to_string(directory.path().join("package.json")).unwrap(),
        PACKAGE_JSON
    );
}

// A ship must start from the configured release start point branch. Running it
// on the production branch refuses before creating a release branch or tag,
// because start would otherwise silently base the release on develop.
#[test]
fn refuses_when_not_on_release_start_point() {
    let directory = setup_package_repo();
    git(directory.path(), &["checkout", "main"]);
    let main_tip = branch_tip(directory.path(), "main");

    let shipped = git_flow(directory.path(), &["release", "ship", "--patch"]);
    let output = output_text(&shipped);
    assert!(!shipped.status.success());
    assert!(
        output.contains("release ship must be run from the release start point branch 'develop' (currently on 'main')"),
        "unexpected error: {output}"
    );
    assert_eq!(current_branch(directory.path()), "main");
    assert_eq!(branch_tip(directory.path(), "main"), main_tip);
    assert!(!branch_exists(directory.path(), "release/0.1.1"));
    assert!(!tag_exists(directory.path(), "0.1.1"));
}

// Reusing an existing release tag would let finish skip tag creation silently
// after mutating branches, so ship rejects the collision during preflight.
#[test]
fn refuses_existing_release_tag_before_mutating() {
    let directory = setup_package_repo();
    git(directory.path(), &["tag", "0.1.1"]);

    let shipped = git_flow(directory.path(), &["release", "ship", "--patch"]);
    let output = output_text(&shipped);
    assert!(!shipped.status.success());
    assert!(
        output.contains("tag '0.1.1' already exists; choose a different release version"),
        "unexpected error: {output}"
    );
    assert_eq!(current_branch(directory.path()), "develop");
    assert!(!branch_exists(directory.path(), "release/0.1.1"));
    assert_eq!(
        fs::read_to_string(directory.path().join("package.json")).unwrap(),
        PACKAGE_JSON
    );
}

// Without the opt-in --push flag, a ship remains local: neither the updated
// branches nor the release tag appear on the configured remote.
#[test]
fn does_not_push_by_default() {
    let (directory, _remote) = setup_package_repo_with_remote();

    let shipped = git_flow(directory.path(), &["release", "ship", "--patch"]);
    assert!(
        shipped.status.success(),
        "release ship failed: {}",
        output_text(&shipped)
    );

    assert!(!branch_matches_remote(directory.path(), "main"));
    assert!(!branch_matches_remote(directory.path(), "develop"));
    assert!(!remote_tag_exists(directory.path(), "0.1.1"));
    assert!(!remote_branch_exists(directory.path(), "release/0.1.1"));
}

// With --push, the completed release publishes the updated production and
// child branches together with the release tag, while still keeping the
// remote release branch policy and deleting the local release branch.
#[test]
fn pushes_branches_and_tag_when_requested() {
    let (directory, _remote) = setup_package_repo_with_remote();

    let shipped = git_flow(directory.path(), &["release", "ship", "--patch", "--push"]);
    assert!(
        shipped.status.success(),
        "release ship failed: {}",
        output_text(&shipped)
    );

    assert!(branch_matches_remote(directory.path(), "main"));
    assert!(branch_matches_remote(directory.path(), "develop"));
    assert!(remote_tag_exists(directory.path(), "0.1.1"));
    assert!(!remote_branch_exists(directory.path(), "release/0.1.1"));
}

// Excluded manifests stay unchanged and a project-specific updater runs with
// the release version from the repository root; its output is included in the
// version-bump commit.
#[cfg(unix)]
#[test]
fn excludes_manifests_and_runs_update_command() {
    use std::os::unix::fs::PermissionsExt;

    let directory = setup_package_repo();
    let root = directory.path();
    fs::create_dir_all(root.join("nested")).expect("create nested directory");
    fs::write(
        root.join("nested/package.json"),
        "{\n  \"name\": \"nested\",\n  \"version\": \"9.9.9\"\n}\n",
    )
    .expect("write nested manifest");
    fs::create_dir_all(root.join("scripts")).expect("create scripts directory");
    let updater = root.join("scripts/update-version");
    fs::write(&updater, "#!/bin/sh\nprintf '%s' \"$1\" > CUSTOM_VERSION\n").expect("write updater");
    fs::set_permissions(&updater, fs::Permissions::from_mode(0o755))
        .expect("make updater executable");
    git(root, &["add", "."]);
    git(
        root,
        &["commit", "-m", "chore: add nested package and updater"],
    );

    let shipped = git_flow(
        root,
        &[
            "release",
            "ship",
            "2.0.0",
            "--exclude",
            "nested/package.json",
            "--update-command",
            "scripts/update-version",
        ],
    );
    assert!(
        shipped.status.success(),
        "release ship failed: {}",
        output_text(&shipped)
    );

    assert!(git_show(root, "main:package.json").contains("\"version\": \"2.0.0\""));
    assert!(git_show(root, "main:nested/package.json").contains("\"version\": \"9.9.9\""));
    assert_eq!(git_show(root, "main:CUSTOM_VERSION"), "2.0.0");
    assert!(tag_exists(root, "2.0.0"));
}
