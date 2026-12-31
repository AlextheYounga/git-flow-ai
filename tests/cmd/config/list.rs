use super::support::{committed_repository, run_git, run_git_flow};

// An uninitialized repository still supports config listing as an informative
// no-op. Successful exit and setup guidance let users discover initialization
// without requiring the configuration they are trying to inspect.
#[test]
fn uninitialized_config_list_explains_how_to_initialize() {
    let directory = committed_repository();

    let output = run_git_flow(directory.path(), &["config", "list"]);
    assert!(
        output.status.success(),
        "config list failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Git-flow is not initialized in this repository."));
    assert!(stdout.contains("Run 'git-flow init' to set up git-flow configuration."));
}

// The list command exposes the persisted parent relationships and topic
// defaults that start/finish rely on. Re-reading Git config through the CLI's
// actual rendering path establishes the user-visible configuration, not just
// the in-memory preset.
#[test]
fn lists_default_base_and_topic_configuration() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());

    let output = run_git_flow(directory.path(), &["config", "list"]);
    assert!(
        output.status.success(),
        "config list failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("main → (root)"));
    assert!(stdout.contains("develop → main"));
    assert!(stdout.contains("feature:"));
    assert!(stdout.contains("  Parent: develop"));
    assert!(stdout.contains("  Prefix: feature/"));
    assert!(stdout.contains("fix:"));
    assert!(stdout.contains("  Prefix: fix/"));
    assert!(stdout.contains("refactor:"));
    assert!(stdout.contains("  Prefix: refactor/"));
    assert!(stdout.contains("  Creates tags: yes"));
}

// The config map and the source implementation use hash-based storage upstream,
// so output ordering is a product guarantee rather than an incidental property.
// Repeated command executions must keep trunks, child bases, and topic types in
// alphabetical order even when extra configuration has been added.
#[test]
fn lists_base_branches_and_topic_types_in_stable_order() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    for (key, value) in [
        ("gitflow.branch.archive.type", "base"),
        ("gitflow.branch.staging.type", "base"),
        ("gitflow.branch.staging.parent", "main"),
    ] {
        run_git(directory.path(), &["config", key, value]);
    }

    let outputs: Vec<_> = (0..5)
        .map(|_| {
            let output = run_git_flow(directory.path(), &["config", "list"]);
            assert!(
                output.status.success(),
                "config list failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).into_owned()
        })
        .collect();
    assert!(outputs.iter().all(|output| output == &outputs[0]));
    let stdout = &outputs[0];
    let branch_lines: Vec<_> = stdout.lines().filter(|line| line.contains("→")).collect();
    assert_eq!(
        branch_lines,
        [
            "  archive → (root)",
            "  main → (root)",
            "  develop → main",
            "  staging → main",
        ]
    );
    let topic_section = stdout
        .split("Topic branch types:\n")
        .nth(1)
        .expect("topic section");
    let topic_headers: Vec<_> = topic_section
        .split('─')
        .next()
        .expect("topic section terminator")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with(' ') && line.ends_with(':'))
        .collect();
    assert_eq!(
        topic_headers,
        [
            "feature:",
            "fix:",
            "hotfix:",
            "refactor:",
            "release:",
            "support:"
        ]
    );
}

// A configured branch name may contain dots; splitting on every dot would
// invent a phantom `custom` branch and lose the actual relationship. Init plus
// list exercises the real Git config serialization and the parser together.
#[test]
fn lists_dotted_base_names_without_phantom_branches() {
    let directory = committed_repository();
    let init = run_git_flow(
        directory.path(),
        &[
            "init",
            "--preset=classic",
            "--main=custom.main",
            "--develop=custom.dev",
        ],
    );
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    let output = run_git_flow(directory.path(), &["config", "list"]);
    assert!(
        output.status.success(),
        "config list failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("custom.main → (root)"));
    assert!(stdout.contains("custom.dev → custom.main"));
    assert!(!stdout.contains("custom → (root)"));
}
