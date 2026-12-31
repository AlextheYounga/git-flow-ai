use std::process::Command;

// Outside a repository, `git flow version` must still be a reliable
// introspection command rather than requiring configuration lookup. Successful
// exit, the exact stdout line, and empty stderr protect both that independence
// and the bare first token expected by git-flow-compatible tooling.
#[test]
fn prints_version_outside_a_repository() {
    let directory = tempfile::tempdir().expect("create temporary directory");
    let output = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .arg("version")
        .current_dir(directory.path())
        .output()
        .expect("run git-flow version");

    assert!(
        output.status.success(),
        "version command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{} (git-flow-next)\n", env!("CARGO_PKG_VERSION"))
    );
    let version = env!("CARGO_PKG_VERSION");
    let segments: Vec<_> = version.split('.').collect();
    assert!(
        segments.len() == 3
            && segments
                .iter()
                .all(|segment| !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit())),
        "expected a bare semantic version, got {version:?}"
    );
    assert!(output.stderr.is_empty());
}

// In an unconfigured Git repository, the version command must not trigger
// first-run shared-config activation or require git-flow initialization. The
// exact stdout and empty stderr show that it stays available without leaking
// repository setup hints into output consumed by scripts.
#[test]
fn prints_version_in_an_uninitialized_repository() {
    let directory = tempfile::tempdir().expect("create temporary directory");
    let init = Command::new("git")
        .args(["init", "--initial-branch=main"])
        .current_dir(directory.path())
        .output()
        .expect("initialize temporary Git repository");
    assert!(
        init.status.success(),
        "git init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    let output = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .arg("version")
        .current_dir(directory.path())
        .output()
        .expect("run git-flow version");

    assert!(
        output.status.success(),
        "version command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{} (git-flow-next)\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}
