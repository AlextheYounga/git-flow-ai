use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use semver::Version;
use serde_json::Value;
use toml_edit::DocumentMut;

use super::{VersionSelection, output};
use crate::{errors::FlowError, git::Repo};

pub fn infer(
    repo: &Repo,
    files: &[PathBuf],
    excluded: &HashSet<PathBuf>,
    selection: VersionSelection,
) -> Result<String, FlowError> {
    let root = repo.work_tree();
    let mut current: Option<(Version, &Path)> = None;
    let mut unavailable: Option<(&Path, &str)> = None;
    for path in files.iter().filter(|path| !excluded.contains(*path)) {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if !matches!(name, "Cargo.toml" | "package.json" | "pyproject.toml") {
            continue;
        }
        let absolute = root.join(path);
        if fs::symlink_metadata(&absolute)
            .map_err(|error| FlowError::InvalidInput(format!("{}: {error}", path.display())))?
            .file_type()
            .is_symlink()
        {
            return Err(FlowError::InvalidInput(format!(
                "refusing to read symlink: {}",
                path.display()
            )));
        }
        let text = fs::read_to_string(&absolute)
            .map_err(|error| FlowError::InvalidInput(format!("{}: {error}", path.display())))?;
        let mut versions = Vec::new();
        match name {
            "Cargo.toml" => {
                let metadata = output(
                    root,
                    "cargo",
                    [
                        "metadata",
                        "--no-deps",
                        "--locked",
                        "--format-version",
                        "1",
                        "--manifest-path",
                        absolute.to_str().ok_or_else(|| {
                            FlowError::InvalidInput("non-UTF-8 Cargo manifest path".to_owned())
                        })?,
                    ],
                )?;
                let metadata: Value = serde_json::from_str(&metadata).map_err(|error| {
                    FlowError::InvalidInput(format!("invalid cargo metadata: {error}"))
                })?;
                let packages = metadata["packages"]
                    .as_array()
                    .ok_or_else(|| FlowError::InvalidInput("missing Cargo packages".to_owned()))?;
                for package in packages {
                    if package["manifest_path"]
                        .as_str()
                        .is_some_and(|candidate| Path::new(candidate) == absolute)
                    {
                        versions.push(
                            package["version"]
                                .as_str()
                                .ok_or_else(|| {
                                    FlowError::InvalidInput(
                                        "missing Cargo package version".to_owned(),
                                    )
                                })?
                                .to_owned(),
                        );
                    }
                }
            }
            "package.json" => {
                let json: Value = serde_json::from_str(&text).map_err(|error| {
                    FlowError::InvalidInput(format!("{}: {error}", path.display()))
                })?;
                if let Some(version) = json.get("version") {
                    versions.push(
                        version
                            .as_str()
                            .ok_or_else(|| {
                                FlowError::InvalidInput(format!(
                                    "{}: version must be a string",
                                    path.display()
                                ))
                            })?
                            .to_owned(),
                    );
                }
            }
            "pyproject.toml" => {
                let doc = text.parse::<DocumentMut>().map_err(|error| {
                    FlowError::InvalidInput(format!("{}: {error}", path.display()))
                })?;
                let project = doc.get("project");
                if project
                    .and_then(|project| project.get("dynamic"))
                    .and_then(|dynamic| dynamic.as_array())
                    .is_some_and(|dynamic| {
                        dynamic
                            .iter()
                            .any(|value| value.as_str() == Some("version"))
                    })
                {
                    unavailable = Some((path, "dynamic version"));
                    continue;
                }
                let project_version = project.and_then(|project| project.get("version"));
                let poetry_version = doc
                    .get("tool")
                    .and_then(|tool| tool.get("poetry"))
                    .and_then(|poetry| poetry.get("version"));
                if project.and_then(|project| project.get("name")).is_some()
                    && project_version.is_none()
                    && poetry_version.is_none()
                {
                    unavailable = Some((path, "no static version"));
                    continue;
                }
                for item in [project_version, poetry_version].into_iter().flatten() {
                    versions.push(
                        item.as_str()
                            .ok_or_else(|| {
                                FlowError::InvalidInput(format!(
                                    "{}: version must be a string",
                                    path.display()
                                ))
                            })?
                            .to_owned(),
                    );
                }
            }
            _ => unreachable!(),
        }
        for raw in versions {
            let parsed = Version::parse(&raw).map_err(|error| {
                FlowError::InvalidInput(format!(
                    "{}: cannot infer version from {raw:?}: {error}",
                    path.display()
                ))
            })?;
            if !parsed.pre.is_empty() || !parsed.build.is_empty() {
                return Err(FlowError::InvalidInput(format!(
                    "{}: cannot infer a release from prerelease or build version {raw}; specify a release version",
                    path.display()
                )));
            }
            if let Some((previous, source)) = &current {
                if *previous != parsed {
                    return Err(FlowError::InvalidInput(format!(
                        "conflicting versions: {} has {previous}, {} has {parsed}; specify a release version",
                        source.display(),
                        path.display()
                    )));
                }
            } else {
                current = Some((parsed, path));
            }
        }
    }
    if let (Some(_), Some((path, reason))) = (&current, unavailable) {
        return Err(FlowError::InvalidInput(format!(
            "{}: {reason} cannot be checked against other manifests; specify a release version",
            path.display()
        )));
    }
    let mut version = match current {
        Some((version, _)) => version,
        None => {
            let context = unavailable
                .map(|(path, reason)| format!("{}: {reason}; ", path.display()))
                .unwrap_or_default();
            super::history::current_version(repo)
                .map_err(|error| {
                    FlowError::InvalidInput(format!(
                        "{context}cannot infer a version from Git history: {error}"
                    ))
                })?
                .ok_or_else(|| {
                    FlowError::InvalidInput(format!(
                        "{context}cannot infer a version from manifests or Git history; specify a release version"
                    ))
                })?
        }
    };
    match selection {
        VersionSelection::Patch => {
            version.patch = version
                .patch
                .checked_add(1)
                .ok_or_else(|| FlowError::InvalidInput("patch version overflow".to_owned()))?;
        }
        VersionSelection::Minor => {
            version.minor = version
                .minor
                .checked_add(1)
                .ok_or_else(|| FlowError::InvalidInput("minor version overflow".to_owned()))?;
            version.patch = 0;
        }
        VersionSelection::Major => {
            version.major = version
                .major
                .checked_add(1)
                .ok_or_else(|| FlowError::InvalidInput("major version overflow".to_owned()))?;
            version.minor = 0;
            version.patch = 0;
        }
        VersionSelection::Explicit(_) => unreachable!(),
    }
    Ok(version.to_string())
}
