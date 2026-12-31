use super::support::{
    branch_exists, config_env, config_value, file_config_value, run_git, run_git_flow_with_env,
    run_git_flow_with_input_env, seed_config, seed_global_identity,
};

fn committed_repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("create repository directory");
    run_git(directory.path(), &["init", "--initial-branch=main"]);
    run_git(directory.path(), &["config", "user.name", "Test User"]);
    run_git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    std::fs::write(directory.path().join("README.md"), "# Test repository")
        .expect("write initial file");
    run_git(directory.path(), &["add", "README.md"]);
    run_git(directory.path(), &["commit", "-m", "Initial commit"]);
    directory
}

// A partial global configuration must overlay individual branch settings onto
// built-in defaults, add custom branch types, and leave unspecified built-ins
// intact. Reading the real local Git config proves init resolved and persisted
// the merged layout rather than silently replacing it with hardcoded defaults.
#[test]
fn partial_global_configuration_overrides_builtin_defaults_and_adds_custom_branch() {
    let directory = committed_repository();
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    for (key, value) in [
        ("gitflow.branch.bugfix.prefix", "fix/"),
        ("gitflow.branch.fix.prefix", "repair/"),
        ("gitflow.branch.fix.upstreamStrategy", "squash"),
        ("gitflow.branch.fix.worktree", "true"),
        ("gitflow.branch.refactor.prefix", "cleanup/"),
        ("gitflow.branch.docs.type", "topic"),
        ("gitflow.branch.docs.parent", "develop"),
        ("gitflow.branch.docs.startPoint", "develop"),
        ("gitflow.branch.docs.prefix", "docs/"),
        ("gitflow.branch.docs.upstreamStrategy", "merge"),
        ("gitflow.branch.docs.downstreamStrategy", "rebase"),
    ] {
        seed_config(&global_file, key, value);
    }
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    for (key, expected) in [
        ("gitflow.branch.fix.prefix", "repair/"),
        ("gitflow.branch.fix.parent", "develop"),
        ("gitflow.branch.fix.startPoint", "develop"),
        ("gitflow.branch.fix.upstreamStrategy", "squash"),
        ("gitflow.branch.fix.downstreamStrategy", "rebase"),
        ("gitflow.branch.fix.worktree", "true"),
        ("gitflow.branch.refactor.prefix", "cleanup/"),
        ("gitflow.branch.refactor.parent", "develop"),
        ("gitflow.branch.refactor.downstreamStrategy", "rebase"),
        ("gitflow.branch.docs.type", "topic"),
        ("gitflow.branch.docs.parent", "develop"),
        ("gitflow.branch.docs.startPoint", "develop"),
        ("gitflow.branch.docs.prefix", "docs/"),
        ("gitflow.branch.docs.upstreamStrategy", "merge"),
        ("gitflow.branch.docs.downstreamStrategy", "rebase"),
        ("gitflow.branch.release.prefix", "release/"),
        ("gitflow.branch.hotfix.prefix", "hotfix/"),
        ("gitflow.branch.support.prefix", "support/"),
    ] {
        assert_eq!(config_value(directory.path(), key), expected, "{key}");
    }
    for key in ["gitflow.branch.bugfix.type", "gitflow.branch.bugfix.prefix"] {
        assert_eq!(config_value(directory.path(), key), "", "{key}");
    }
}

// A globally initialized layout is complete: its branch names and relationships
// are the defaults, so renamed base branches replace built-in names instead of
// being added alongside them. This protects users whose global setup uses
// non-default base branch names or a custom topic layout.
#[test]
fn complete_global_configuration_supplies_the_whole_branch_layout() {
    let seeded = committed_repository();
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let global_init = run_git_flow_with_env(
        seeded.path(),
        &[
            "init",
            "--defaults",
            "--global",
            "--no-create-branches",
            "--main",
            "master",
            "--develop",
            "devel",
            "--feature",
            "feat/",
            "--fix",
            "repair/",
            "--refactor",
            "cleanup/",
            "--release",
            "rel/",
            "--hotfix",
            "hot/",
            "--support",
            "sup/",
        ],
        &env,
    );
    assert!(
        global_init.status.success(),
        "global init failed: {}",
        String::from_utf8_lossy(&global_init.stderr)
    );
    for (key, expected) in [
        ("gitflow.notes.enabled", "true"),
        ("gitflow.branch.release.note", "false"),
    ] {
        assert_eq!(
            file_config_value(seeded.path(), &global_file, key),
            expected,
            "{key}"
        );
    }
    for (key, value) in [
        ("gitflow.branch.docs.type", "topic"),
        ("gitflow.branch.docs.parent", "devel"),
        ("gitflow.branch.docs.startPoint", "devel"),
        ("gitflow.branch.docs.prefix", "docs/"),
        ("gitflow.branch.docs.upstreamStrategy", "merge"),
        ("gitflow.branch.docs.downstreamStrategy", "rebase"),
    ] {
        seed_config(&global_file, key, value);
    }

    let directory = committed_repository();
    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert!(
        output.status.success(),
        "local init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    for (key, expected) in [
        ("gitflow.version", "1.0"),
        ("gitflow.notes.enabled", "true"),
        ("gitflow.branch.master.type", "base"),
        ("gitflow.branch.devel.type", "base"),
        ("gitflow.branch.devel.parent", "master"),
        ("gitflow.branch.feature.parent", "devel"),
        ("gitflow.branch.feature.prefix", "feat/"),
        ("gitflow.branch.fix.parent", "devel"),
        ("gitflow.branch.fix.prefix", "repair/"),
        ("gitflow.branch.refactor.parent", "devel"),
        ("gitflow.branch.refactor.prefix", "cleanup/"),
        ("gitflow.branch.release.prefix", "rel/"),
        ("gitflow.branch.release.note", "false"),
        ("gitflow.branch.hotfix.prefix", "hot/"),
        ("gitflow.branch.support.prefix", "sup/"),
        ("gitflow.branch.docs.parent", "devel"),
        ("gitflow.branch.docs.prefix", "docs/"),
    ] {
        assert_eq!(config_value(directory.path(), key), expected, "{key}");
    }
    for absent in ["main", "develop", "bugfix"] {
        assert_eq!(
            config_value(directory.path(), &format!("gitflow.branch.{absent}.type")),
            "",
            "global layout must not retain built-in {absent}"
        );
    }
}

// Interactive prompts must show the resolved global values as their bracketed
// defaults, and pressing Enter must preserve them, including custom branches
// that have no prompt. A global gitflow.version marker must not block the local
// initialization that makes those defaults concrete.
#[test]
fn interactive_init_uses_global_defaults_as_prompt_defaults() {
    let directory = committed_repository();
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    for (key, value) in [
        ("gitflow.version", "1.0"),
        ("gitflow.branch.feature.prefix", "feat/"),
        ("gitflow.branch.fix.prefix", "repair/"),
        ("gitflow.branch.refactor.prefix", "cleanup/"),
        ("gitflow.branch.release.tagprefix", "v"),
        ("gitflow.branch.hotfix.tagprefix", "v"),
        ("gitflow.branch.docs.type", "topic"),
        ("gitflow.branch.docs.parent", "develop"),
        ("gitflow.branch.docs.startPoint", "develop"),
        ("gitflow.branch.docs.prefix", "docs/"),
        ("gitflow.branch.docs.upstreamStrategy", "merge"),
        ("gitflow.branch.docs.downstreamStrategy", "rebase"),
    ] {
        seed_config(&global_file, key, value);
    }
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);
    let input = "\n\n\n\n\n\n\n\n\n";

    let output = run_git_flow_with_input_env(directory.path(), &["init"], input, &env);
    assert!(
        output.status.success(),
        "interactive init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    for prompt in [
        "Feature branch prefix [feat/]:",
        "Fix branch prefix [repair/]:",
        "Refactor branch prefix [cleanup/]:",
        "Release branch prefix [release/]:",
        "Hotfix branch prefix [hotfix/]:",
        "Support branch prefix [support/]:",
        "Version tag prefix [v]:",
    ] {
        assert!(
            stdout.contains(prompt),
            "missing prompt {prompt:?} in:\n{stdout}"
        );
    }
    for (key, expected) in [
        ("gitflow.branch.feature.prefix", "feat/"),
        ("gitflow.branch.fix.prefix", "repair/"),
        ("gitflow.branch.refactor.prefix", "cleanup/"),
        ("gitflow.branch.release.tagprefix", "v"),
        ("gitflow.branch.hotfix.tagprefix", "v"),
        ("gitflow.branch.docs.parent", "develop"),
        ("gitflow.branch.docs.prefix", "docs/"),
    ] {
        assert_eq!(config_value(directory.path(), key), expected, "{key}");
    }
    assert_eq!(
        super::support::file_config_value(
            directory.path(),
            &global_file,
            "gitflow.branch.fix.prefix"
        ),
        "repair/"
    );
}

// Explicit init flags are the highest precedence source and must override
// matching global defaults while leaving unrelated global defaults intact.
#[test]
fn explicit_init_flags_override_global_defaults() {
    let directory = committed_repository();
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    for (key, value) in [
        ("gitflow.branch.feature.prefix", "global/"),
        ("gitflow.branch.fix.prefix", "globalfix/"),
        ("gitflow.branch.refactor.prefix", "globalrefactor/"),
    ] {
        seed_config(&global_file, key, value);
    }
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(
        directory.path(),
        &["init", "--feature", "local/", "--fix", "localfix/"],
        &env,
    );
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (key, expected) in [
        ("gitflow.branch.feature.prefix", "local/"),
        ("gitflow.branch.fix.prefix", "localfix/"),
        ("gitflow.branch.refactor.prefix", "globalrefactor/"),
        ("gitflow.branch.release.prefix", "release/"),
    ] {
        assert_eq!(config_value(directory.path(), key), expected, "{key}");
    }
}

// A globally configured notes-off setting is part of the resolved init defaults
// and must be written locally rather than being replaced by built-in notes-on.
#[test]
fn global_notes_disabled_is_adopted_by_local_init() {
    let directory = committed_repository();
    let global = tempfile::tempdir().expect("create isolated global config directory");
    let global_file = global.path().join("gitconfig");
    seed_global_identity(&global_file);
    seed_config(&global_file, "gitflow.notes.enabled", "false");
    let env = config_env(&global_file);
    let env = super::support::borrowed_env(&env);

    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &env);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.notes.enabled"),
        "false"
    );

    let started = run_git_flow_with_env(
        directory.path(),
        &["feature", "start", "example", "--no-fetch"],
        &env,
    );
    assert!(
        started.status.success(),
        "feature start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let count = run_git(
        directory.path(),
        &["rev-list", "--count", "develop..feature/example"],
    );
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "0");
}

// `fix` and `refactor` must be fully usable default topics, starting from
// develop like feature and receiving the default note anchor. The removed
// `bugfix` vocabulary must not remain as a command, so a regression that only
// changes the stored config is caught.
#[test]
fn fix_and_refactor_topics_are_usable_defaults() {
    let directory = committed_repository();
    let output = run_git_flow_with_env(directory.path(), &["init", "--defaults"], &[]);
    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    for (topic, name, prefix) in [
        ("fix", "login", "fix/"),
        ("refactor", "cleanup", "refactor/"),
    ] {
        let started =
            run_git_flow_with_env(directory.path(), &[topic, "start", name, "--no-fetch"], &[]);
        assert!(
            started.status.success(),
            "{topic} start failed: {}",
            String::from_utf8_lossy(&started.stderr)
        );
        let branch = format!("{prefix}{name}");
        assert!(branch_exists(directory.path(), &branch));
        let branch_parent = run_git(directory.path(), &["rev-parse", &format!("{branch}^")]);
        let develop_head = run_git(directory.path(), &["rev-parse", "develop"]);
        assert_eq!(branch_parent.stdout, develop_head.stdout);
        let count = run_git(
            directory.path(),
            &["rev-list", "--count", &format!("develop..{branch}")],
        );
        assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "1");
        let subject = run_git(directory.path(), &["log", "-1", "--format=%s", &branch]);
        assert_eq!(
            String::from_utf8_lossy(&subject.stdout).trim(),
            format!("docs(git): note anchor for branch {branch}")
        );
    }

    let removed = run_git_flow_with_env(directory.path(), &["bugfix", "start", "legacy"], &[]);
    assert!(
        !removed.status.success(),
        "bugfix command should no longer exist"
    );
}
