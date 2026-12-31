use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{output, run_command};
use crate::errors::FlowError;

pub struct Workspace {
    manifest: PathBuf,
    excluded_names: Vec<String>,
}

impl Workspace {
    fn args(&self, version: &str, dry_run: bool) -> Vec<String> {
        let mut args = vec![
            "set-version".into(),
            version.into(),
            "--workspace".into(),
            "--manifest-path".into(),
            self.manifest.to_string_lossy().into_owned(),
        ];
        for name in &self.excluded_names {
            args.extend(["--exclude".into(), name.clone()]);
        }
        if dry_run {
            args.push("--dry-run".into());
        }
        args
    }

    pub fn update(&self, root: &Path, version: &str) -> Result<(), FlowError> {
        run_command(root, "cargo", self.args(version, false))
    }
}

pub fn prepare(
    root: &Path,
    files: &[PathBuf],
    excluded: &HashSet<PathBuf>,
    version: &str,
    recognized: &mut HashSet<PathBuf>,
) -> Result<Vec<Workspace>, FlowError> {
    let manifests = files
        .iter()
        .filter(|path| path.file_name().is_some_and(|name| name == "Cargo.toml"));
    let mut workspaces: HashMap<PathBuf, Workspace> = HashMap::new();
    for path in manifests {
        if recognized.contains(path) {
            continue;
        }
        let absolute = root.join(path);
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
        let metadata: Value = serde_json::from_str(&metadata)
            .map_err(|error| FlowError::InvalidInput(format!("invalid cargo metadata: {error}")))?;
        let workspace_root =
            PathBuf::from(metadata["workspace_root"].as_str().ok_or_else(|| {
                FlowError::InvalidInput("missing Cargo workspace root".to_owned())
            })?);
        if !workspace_root.starts_with(root) {
            return Err(FlowError::InvalidInput(format!(
                "Cargo workspace is outside the repository: {}",
                workspace_root.display()
            )));
        }
        if workspaces.contains_key(&workspace_root) {
            continue;
        }
        let members = metadata["workspace_members"]
            .as_array()
            .ok_or_else(|| FlowError::InvalidInput("missing Cargo workspace members".to_owned()))?;
        let packages = metadata["packages"]
            .as_array()
            .ok_or_else(|| FlowError::InvalidInput("missing Cargo packages".to_owned()))?;
        let mut names = Vec::new();
        let mut member_count = 0;
        for package in packages {
            if !members.contains(&package["id"]) {
                continue;
            }
            member_count += 1;
            let manifest = Path::new(package["manifest_path"].as_str().ok_or_else(|| {
                FlowError::InvalidInput("missing Cargo manifest path".to_owned())
            })?);
            let relative = manifest
                .strip_prefix(root)
                .map_err(|_| {
                    FlowError::InvalidInput("Cargo package is outside the repository".to_owned())
                })?
                .to_path_buf();
            if !files.contains(&relative) {
                return Err(FlowError::InvalidInput(format!(
                    "Cargo workspace manifest is not tracked: {}",
                    relative.display()
                )));
            }
            recognized.insert(relative.clone());
            if excluded.contains(&relative) {
                let text = std::fs::read_to_string(manifest).map_err(|error| {
                    FlowError::InvalidInput(format!("{}: {error}", manifest.display()))
                })?;
                let doc = text.parse::<toml_edit::DocumentMut>().map_err(|error| {
                    FlowError::InvalidInput(format!("{}: {error}", manifest.display()))
                })?;
                if doc
                    .get("package")
                    .and_then(|package| package.get("version"))
                    .and_then(|version| version.get("workspace"))
                    .and_then(|workspace| workspace.as_bool())
                    == Some(true)
                {
                    return Err(FlowError::InvalidInput(format!(
                        "excluded Cargo package {} inherits its workspace version",
                        relative.display()
                    )));
                }
                names.push(
                    package["name"]
                        .as_str()
                        .ok_or_else(|| {
                            FlowError::InvalidInput("missing Cargo package name".to_owned())
                        })?
                        .to_owned(),
                );
            }
        }
        if names.len() == member_count {
            continue;
        }
        let workspace = Workspace {
            manifest: workspace_root.join("Cargo.toml"),
            excluded_names: names,
        };
        output(root, "cargo", workspace.args(version, true))?;
        workspaces.insert(workspace_root, workspace);
    }
    let mut workspaces: Vec<_> = workspaces.into_values().collect();
    workspaces.sort_by(|a, b| a.manifest.cmp(&b.manifest));
    Ok(workspaces)
}
