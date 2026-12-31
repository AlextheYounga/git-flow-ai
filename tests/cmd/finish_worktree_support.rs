use super::support::{git, git_flow};

pub(super) fn topic_worktree(directory: &std::path::Path, destination_root: &std::path::Path) {
    let template = format!("{}/{{{{ branch }}}}", destination_root.display());
    git(directory, &["config", "gitflow.worktreePath", &template]);
    let started = git_flow(
        directory,
        &[
            "feature",
            "start",
            "example",
            "--worktree",
            "--no-fetch",
            "--quiet",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
}
