use std::collections::HashMap;

use semver::Version;

use crate::{errors::FlowError, git::Repo};

// Only stable release markers on the current history are candidates. A tag
// identifies the release at its commit more directly than its commit subject.
pub fn current_version(repo: &Repo) -> Result<Option<Version>, FlowError> {
    let mut tags: HashMap<String, Vec<Version>> = HashMap::new();
    for (commit, name) in repo
        .merged_tags()
        .map_err(|error| FlowError::git("inspect release tags", error))?
    {
        if let Some(version) = stable_version(&name) {
            tags.entry(commit).or_default().push(version);
        }
    }
    for (commit, subject) in repo
        .log_commit_subjects()
        .map_err(|error| FlowError::git("inspect release history", error))?
    {
        if let Some(version) = tags.get(&commit).and_then(|versions| versions.iter().max()) {
            return Ok(Some(version.clone()));
        }
        if let Some(version) = subject
            .strip_prefix("build: bump version to ")
            .or_else(|| subject.strip_prefix("Release "))
            .and_then(stable_version)
        {
            return Ok(Some(version));
        }
    }
    Ok(None)
}

fn stable_version(raw: &str) -> Option<Version> {
    let version = Version::parse(raw.strip_prefix('v').unwrap_or(raw)).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}
