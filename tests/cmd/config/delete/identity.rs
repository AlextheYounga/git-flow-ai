use super::super::support::{committed_repository, git_output, run_git_flow};

// Delete accepts case-variant names but removes the single canonical Git-config
// subsection. This keeps old definitions from resurfacing on a later load.
#[test]
fn deletes_base_and_topic_definitions_by_case_insensitive_name() {
    let directory = committed_repository();
    let init = run_git_flow(directory.path(), &["init", "--defaults"]);
    assert!(init.status.success());
    let base = run_git_flow(directory.path(), &["config", "add", "base", "V9_Release"]);
    assert!(base.status.success());
    let deleted_base = run_git_flow(
        directory.path(),
        &["config", "delete", "base", "v9_release"],
    );
    assert!(
        deleted_base.status.success(),
        "case-insensitive base delete failed: {}",
        String::from_utf8_lossy(&deleted_base.stderr)
    );
    for name in ["V9_Release", "v9_release"] {
        let pattern = format!("^gitflow\\.branch\\.{name}\\.");
        assert!(
            !git_output(
                directory.path(),
                &["config", "--local", "--get-regexp", &pattern]
            )
            .status
            .success(),
            "unexpected config remains for {name}"
        );
    }

    let topic = run_git_flow(
        directory.path(),
        &[
            "config",
            "add",
            "topic",
            "QA_Feature",
            "develop",
            "--prefix=qa/",
        ],
    );
    assert!(topic.status.success());
    let deleted_topic = run_git_flow(
        directory.path(),
        &["config", "delete", "topic", "qa_feature"],
    );
    assert!(
        deleted_topic.status.success(),
        "case-insensitive topic delete failed: {}",
        String::from_utf8_lossy(&deleted_topic.stderr)
    );
    for name in ["QA_Feature", "qa_feature"] {
        let pattern = format!("^gitflow\\.branch\\.{name}\\.");
        assert!(
            !git_output(
                directory.path(),
                &["config", "--local", "--get-regexp", &pattern]
            )
            .status
            .success(),
            "unexpected config remains for {name}"
        );
    }
}
