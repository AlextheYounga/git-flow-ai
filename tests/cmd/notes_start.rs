use super::support::{git, git_flow, initialize, repository};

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

// Note anchors are opt-in by default, can be enabled globally or per topic
// type, and accept explicit CLI overrides so unrelated branch histories stay
// unchanged unless the user or repository chooses to add branch metadata.
#[test]
fn resolves_note_selection_from_defaults_config_and_cli() {
    for (scenario, config, flags, anchor_expected) in [
        ("default off", None, &[][..], false),
        ("explicit on", None, &["--note"][..], true),
        (
            "global on",
            Some(("gitflow.notes.enabled", "true")),
            &[][..],
            true,
        ),
        (
            "topic on",
            Some(("gitflow.branch.feature.note", "true")),
            &[][..],
            true,
        ),
        (
            "command-line off",
            Some(("gitflow.notes.enabled", "true")),
            &["--no-note"][..],
            false,
        ),
        (
            "explicit false",
            Some(("gitflow.notes.enabled", "true")),
            &["--note=false"][..],
            false,
        ),
    ] {
        let directory = repository();
        initialize(directory.path());
        if let Some((key, value)) = config {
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

// Creating a metadata-only anchor must not commit staged project changes;
// otherwise opting into notes could silently steal the user's next commit.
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
