use super::super::support::{committed_repository, git_output, run_git, run_git_flow};

// Shared topic definitions are written to .gitflow and synchronized back into
// local Git config, keeping team configuration and the current checkout aligned.
// The upstream scenario also starts the new type; that assertion is deferred
// until topic-start commands are ported.
#[test]
fn shared_topic_add_updates_file_and_local_config() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(
        init.status.success(),
        "shared init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    let added = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "qa", "develop", "--shared"],
    );
    assert!(
        added.status.success(),
        "shared topic add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    for args in [
        vec![
            "config",
            "--file",
            ".gitflow",
            "--get",
            "gitflow.branch.qa.type",
        ],
        vec!["config", "--local", "--get", "gitflow.branch.qa.type"],
    ] {
        assert_eq!(
            String::from_utf8_lossy(&run_git(directory.path(), &args).stdout).trim(),
            "topic"
        );
    }
}

// --shared targets an existing committed .gitflow rather than creating one on
// demand. The diagnostic points to the matching init mode and the absent file
// proves a failed command did not silently change the repository setup.
#[test]
fn shared_topic_add_requires_an_existing_shared_file() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let output = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "qa", "develop", "--shared"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("init --shared"));
    assert!(!directory.path().join(".gitflow").exists());
}

// Shared CRUD reads the committed .gitflow directly, so it can configure a
// checkout that has not activated local Git-flow settings yet. This protects
// the first shared edit from depending on local initialization state.
#[test]
fn shared_topic_add_works_without_local_initialization() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--shared", "--defaults"]);
    assert!(init.status.success());
    run_git(
        directory.path(),
        &["config", "--local", "--remove-section", "gitflow"],
    );
    run_git(
        directory.path(),
        &["config", "--local", "gitflow.shared.autoInit", "true"],
    );
    assert!(
        !git_output(
            directory.path(),
            &["config", "--local", "--get", "gitflow.version"]
        )
        .status
        .success()
    );

    let added = run_git_flow(
        directory.path(),
        &["config", "add", "topic", "qa", "develop", "--shared"],
    );
    assert!(
        added.status.success(),
        "shared add without local initialization failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &[
                    "config",
                    "--file",
                    ".gitflow",
                    "--get",
                    "gitflow.branch.qa.type"
                ]
            )
            .stdout
        )
        .trim(),
        "topic"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &run_git(
                directory.path(),
                &["config", "--local", "--get", "gitflow.branch.qa.type"]
            )
            .stdout
        )
        .trim(),
        "topic"
    );
}
