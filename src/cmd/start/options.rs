use clap::ArgMatches;

use crate::{
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

pub(super) fn resolve_worktree_overrides(matches: &ArgMatches) -> (Option<bool>, String) {
    let mut intent = None;
    let mut last_index = 0;

    if let (Some(indices), Some(values)) = (
        matches.indices_of("worktree"),
        matches.get_many::<bool>("worktree"),
    ) {
        for (index, value) in indices.zip(values) {
            if index >= last_index {
                last_index = index;
                intent = Some(*value);
            }
        }
    }
    if let (Some(indices), Some(values)) = (
        matches.indices_of("no-worktree"),
        matches.get_many::<bool>("no-worktree"),
    ) {
        for (index, value) in indices.zip(values) {
            if index >= last_index {
                last_index = index;
                intent = Some(!*value);
            }
        }
    }

    let path = matches
        .get_many::<String>("worktree-path")
        .and_then(|mut values| values.next_back())
        .cloned()
        .unwrap_or_default();
    if !path.trim().is_empty()
        && matches
            .indices_of("worktree-path")
            .and_then(|mut indices| indices.next_back())
            .is_some_and(|index| index >= last_index)
    {
        intent = Some(true);
    }
    (intent, path)
}

pub(super) fn note_template(repo: &Repo) -> Result<Option<std::path::PathBuf>, FlowError> {
    let configured = git::read_config(
        repo.work_tree(),
        "gitflow.notes.template",
        &ConfigScope::Default,
    )
    .map_err(|error| FlowError::git("read note template configuration", error))?;
    let explicit = configured.as_ref().is_some_and(|path| !path.is_empty());
    let path = if let Some(path) = configured.filter(|path| !path.is_empty()) {
        let path = std::path::PathBuf::from(path);
        if path.is_absolute() {
            path
        } else {
            repo.work_tree().join(path)
        }
    } else {
        repo.common_git_dir()
            .map_err(|error| FlowError::git("locate Git common directory", error))?
            .join("gitflow")
            .join("notes-template")
    };

    match std::fs::read(&path) {
        Ok(_) => Ok(Some(path)),
        Err(error) if !explicit && error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(FlowError::git(
            "read note template",
            format!("{}: {error}", path.display()),
        )),
    }
}
