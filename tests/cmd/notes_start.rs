use super::support::{config_value, git, git_flow, initialize, repository};

// An opted-in topic must have an empty anchor commit carrying its template
// note; the commit makes branch context attachable without changing project
// files or consuming staged work.
#[test]
fn creates_an_empty_note_anchor_and_attaches_the_template() {
    let directory = repository();
    initialize(directory.path());
    let template = directory.path().join("note-template");
    std::fs::write(&template, "Purpose: test\n").expect("write note template");
    git(
        directory.path(),
        &[
            "config",
            "gitflow.notes.template",
            template.to_str().expect("UTF-8 template path"),
        ],
    );

    let started = git_flow(
        directory.path(),
        &["feature", "start", "example", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["rev-list", "--count", "develop..feature/example"]
            )
            .stdout
        )
        .trim(),
        "1"
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["log", "-1", "--format=%s", "feature/example"]
            )
            .stdout
        )
        .trim(),
        "docs(git): note anchor for branch feature/example"
    );
    assert!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["diff", "--stat", "develop", "feature/example"]
            )
            .stdout
        )
        .trim()
        .is_empty()
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["notes", "show", "feature/example"]).stdout
        )
        .trim(),
        "Purpose: test"
    );
}

// Note anchors are on by default, can be disabled globally or per topic type,
// and accept explicit CLI overrides. This protects the precedence chain:
// command-level config, then branch-type note, then --no-note/--note.
#[test]
fn resolves_note_selection_from_defaults_config_and_cli() {
    for (scenario, config, flags, anchor_expected) in [
        ("default on", &[][..], &[][..], true),
        ("explicit off", &[][..], &["--no-note"][..], false),
        (
            "global off",
            &[("gitflow.notes.enabled", "false")][..],
            &[][..],
            false,
        ),
        (
            "explicit on over global off",
            &[("gitflow.notes.enabled", "false")][..],
            &["--note"][..],
            true,
        ),
        (
            "topic off over default",
            &[("gitflow.branch.feature.note", "false")][..],
            &[][..],
            false,
        ),
        (
            "topic on over global off",
            &[
                ("gitflow.notes.enabled", "false"),
                ("gitflow.branch.feature.note", "true"),
            ][..],
            &[][..],
            true,
        ),
        ("explicit false", &[][..], &["--note=false"][..], false),
    ] {
        let directory = repository();
        initialize(directory.path());
        for (key, value) in config {
            git(directory.path(), &["config", key, value]);
        }

        let mut arguments = vec!["feature", "start", "example", "--no-fetch"];
        arguments.extend_from_slice(flags);
        let started = git_flow(directory.path(), &arguments);
        assert!(
            started.status.success(),
            "{scenario}: start failed: {}",
            String::from_utf8_lossy(&started.stderr)
        );
        let count = String::from_utf8_lossy(
            &git(
                directory.path(),
                &["rev-list", "--count", "develop..feature/example"],
            )
            .stdout,
        )
        .trim()
        .parse::<usize>()
        .expect("read branch commit count");
        assert_eq!(
            count,
            usize::from(anchor_expected),
            "{scenario}: unexpected note-anchor count"
        );
    }
}

// Init persists the notes defaults: notes mode is true globally, while release
// carries an explicit branch-level false. Reading Git config establishes the
// stored defaults that later starts resolve without extra setup.
#[test]
fn init_persists_notes_defaults_with_release_exception() {
    let directory = repository();
    initialize(directory.path());

    assert_eq!(
        config_value(directory.path(), "gitflow.notes.enabled").as_deref(),
        Some("true")
    );
    assert_eq!(
        config_value(directory.path(), "gitflow.branch.release.note").as_deref(),
        Some("false")
    );
}

// Release branches are the built-in exception: they create no note anchor by
// default, but an explicit branch setting or CLI flag can still enable one.
#[test]
fn release_notes_off_by_default_but_overridable() {
    let directory = repository();
    initialize(directory.path());
    let started = git_flow(
        directory.path(),
        &["release", "start", "1.0.0", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "release start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let count = git(
        directory.path(),
        &["rev-list", "--count", "develop..release/1.0.0"],
    );
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "0");

    let branch_override = repository();
    initialize(branch_override.path());
    git(
        branch_override.path(),
        &["config", "gitflow.branch.release.note", "true"],
    );
    let started = git_flow(
        branch_override.path(),
        &["release", "start", "2.0.0", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "configured release start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let count = git(
        branch_override.path(),
        &["rev-list", "--count", "develop..release/2.0.0"],
    );
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "1");

    let cli_override = repository();
    initialize(cli_override.path());
    let started = git_flow(
        cli_override.path(),
        &["release", "start", "3.0.0", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "explicit release note start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let count = git(
        cli_override.path(),
        &["rev-list", "--count", "develop..release/3.0.0"],
    );
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "1");
}

// Custom topic types inherit the notes-on default because the setting is global
// rather than only listed for the built-in topics.
#[test]
fn custom_topic_inherits_default_notes() {
    let directory = repository();
    initialize(directory.path());
    let added = git_flow(
        directory.path(),
        &["config", "add", "topic", "docs", "develop"],
    );
    assert!(
        added.status.success(),
        "config add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );

    let started = git_flow(directory.path(), &["docs", "start", "guide", "--no-fetch"]);
    assert!(
        started.status.success(),
        "custom topic start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let count = git(
        directory.path(),
        &["rev-list", "--count", "develop..docs/guide"],
    );
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "1");
}

// Creating a metadata-only anchor must not commit staged project changes;
// otherwise the default note anchor could silently steal the user's next commit.
#[test]
fn leaves_staged_changes_outside_the_anchor_commit() {
    let directory = repository();
    initialize(directory.path());
    std::fs::write(directory.path().join("staged.txt"), "in progress\n")
        .expect("write staged change");
    git(directory.path(), &["add", "staged.txt"]);

    let started = git_flow(
        directory.path(),
        &["feature", "start", "example", "--note", "--no-fetch"],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(
            &git(directory.path(), &["diff", "--cached", "--name-only"]).stdout
        )
        .trim(),
        "staged.txt"
    );
    assert!(
        String::from_utf8_lossy(
            &git(
                directory.path(),
                &["diff", "--name-only", "develop", "feature/example"]
            )
            .stdout
        )
        .trim()
        .is_empty()
    );
}
