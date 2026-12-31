use std::ffi;
use std::{
    collections::HashSet,
    env, fs, io,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use toml_edit::{DocumentMut, value};

use super::{cargo, run_command};
use crate::errors::FlowError;

struct Edit {
    path: PathBuf,
    content: String,
}

pub struct Plan {
    cargo: Vec<cargo::Workspace>,
    edits: Vec<Edit>,
    npm_locks: Vec<PathBuf>,
    pnpm_locks: Vec<PathBuf>,
    yarn_locks: Vec<PathBuf>,
    uv_locks: Vec<PathBuf>,
}

impl Plan {
    pub fn prepare(
        root: &Path,
        files: &[PathBuf],
        excluded: &HashSet<PathBuf>,
        version: &str,
        has_updater: bool,
    ) -> Result<Self, FlowError> {
        for path in files {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                "Cargo.toml"
                    | "package.json"
                    | "pyproject.toml"
                    | "package-lock.json"
                    | "pnpm-lock.yaml"
                    | "yarn.lock"
                    | "uv.lock"
            ) && fs::symlink_metadata(root.join(path))
                .map_err(|error| FlowError::InvalidInput(format!("{}: {error}", path.display())))?
                .file_type()
                .is_symlink()
            {
                return Err(FlowError::InvalidInput(format!("refusing to update symlink: {}", path.display())));
            }
        }
        let mut recognized = HashSet::new();
        let cargo = cargo::prepare(root, files, excluded, version, &mut recognized)?;
        let mut edits = Vec::new();
        let mut npm_locks = Vec::new();
        let mut pnpm_locks = Vec::new();
        let mut yarn_locks = Vec::new();
        let mut uv_locks = Vec::new();
        for path in files {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            match name {
                "package.json" => {
                    let text = read(root, path)?;
                    let mut json: Value = serde_json::from_str(&text)
                        .map_err(|error| FlowError::InvalidInput(format!("{}: {error}", path.display())))?;
                    if let Some(current) = json.get_mut("version") {
                        if !current.is_string() {
                            return Err(FlowError::InvalidInput(format!(
                                "{}: version must be a string",
                                path.display()
                            )));
                        }
                        recognized.insert(path.clone());
                        if !excluded.contains(path) && current.as_str() != Some(version) {
                            *current = Value::String(version.into());
                            let mut content = serde_json::to_string_pretty(&json)
                                .map_err(|error| FlowError::InvalidInput(error.to_string()))?;
                            content.push('\n');
                            edits.push(Edit { path: path.clone(), content });
                        }
                    }
                }
                "pyproject.toml" => {
                    let text = read(root, path)?;
                    let mut doc = text
                        .parse::<DocumentMut>()
                        .map_err(|error| FlowError::InvalidInput(format!("{}: {error}", path.display())))?;
                    let project = doc.get("project");
                    let dynamic = project
                        .and_then(|project| project.get("dynamic"))
                        .and_then(|dynamic| dynamic.as_array())
                        .is_some_and(|dynamic| dynamic.iter().any(|value| value.as_str() == Some("version")));
                    if dynamic {
                        recognized.insert(path.clone());
                        if !excluded.contains(path) && !has_updater {
                            return Err(FlowError::InvalidInput(format!(
                                "{}: dynamic Python versions require a project-specific updater",
                                path.display()
                            )));
                        }
                        continue;
                    }
                    let has_project = project.and_then(|project| project.get("version")).is_some();
                    let has_poetry = doc
                        .get("tool")
                        .and_then(|tool| tool.get("poetry"))
                        .and_then(|poetry| poetry.get("version"))
                        .is_some();
                    if project.and_then(|project| project.get("name")).is_some() && !has_project && !has_poetry {
                        recognized.insert(path.clone());
                        if !excluded.contains(path) && !has_updater {
                            return Err(FlowError::InvalidInput(format!(
                                "{}: no static Python version; provide --update-command",
                                path.display()
                            )));
                        }
                        continue;
                    }
                    if has_project || has_poetry {
                        let mut needs_update = false;
                        for target in [
                            has_project.then(|| &doc["project"]["version"]),
                            has_poetry.then(|| &doc["tool"]["poetry"]["version"]),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            if !target.is_str() {
                                return Err(FlowError::InvalidInput(format!(
                                    "{}: version must be a string",
                                    path.display()
                                )));
                            }
                            needs_update |= target.as_str() != Some(version);
                        }
                        recognized.insert(path.clone());
                        if !excluded.contains(path) && needs_update {
                            if has_project {
                                replace_version(&mut doc["project"]["version"], version);
                            }
                            if has_poetry {
                                replace_version(&mut doc["tool"]["poetry"]["version"], version);
                            }
                            edits.push(Edit { path: path.clone(), content: doc.to_string() });
                        }
                    }
                }
                _ => {}
            }
        }
        for path in excluded {
            if !recognized.contains(path) {
                return Err(FlowError::InvalidInput(format!(
                    "excluded path is not a supported package manifest: {}",
                    path.display()
                )));
            }
        }
        if !recognized.is_empty() && recognized.iter().all(|path| excluded.contains(path)) && !has_updater {
            return Err(FlowError::InvalidInput("all supported package manifests are excluded".to_owned()));
        }
        // An unchanged project can be released by tag without touching any
        // lockfiles or requiring their package managers.
        if !edits.is_empty() || !cargo.is_empty() || has_updater {
            for path in files {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                match name {
                    "package-lock.json" => npm_locks.push(path.parent().unwrap_or(Path::new("")).to_path_buf()),
                    "pnpm-lock.yaml" => pnpm_locks.push(path.parent().unwrap_or(Path::new("")).to_path_buf()),
                    "yarn.lock" => {
                        let directory = path.parent().unwrap_or(Path::new(""));
                        let contents = read(root, path)?;
                        let is_modern = contents.lines().any(|line| line == "__metadata:");
                        if is_modern {
                            if !has_updater {
                                return Err(FlowError::InvalidInput(format!(
                                    "{}: modern Yarn lockfiles require --update-command",
                                    path.display()
                                )));
                            }
                            continue;
                        }
                        let package_path = directory.join("package.json");
                        if root.join(&package_path).is_file() {
                            let package: Value =
                                serde_json::from_str(&read(root, &package_path)?).map_err(|error| {
                                    FlowError::InvalidInput(format!("{}: {error}", package_path.display()))
                                })?;
                            if package.get("workspaces").is_some() {
                                if !has_updater {
                                    return Err(FlowError::InvalidInput(format!(
                                        "{}: Yarn Classic workspaces require --update-command to avoid modifying workspace installations",
                                        path.display()
                                    )));
                                }
                                continue;
                            }
                        }
                        let yarn = match super::output(&root.join(directory), "yarn", ["--version"]) {
                            Ok(version) => version,
                            Err(_) if has_updater => continue,
                            Err(error) => return Err(error),
                        };
                        if !yarn.trim().starts_with("1.") {
                            if !has_updater {
                                return Err(FlowError::InvalidInput(format!(
                                    "{}: Yarn Classic is required; use --update-command for other Yarn versions",
                                    path.display()
                                )));
                            }
                            continue;
                        }
                        yarn_locks.push(directory.to_path_buf());
                    }
                    "uv.lock" => uv_locks.push(path.parent().unwrap_or(Path::new("")).to_path_buf()),
                    "poetry.lock" | "Pipfile.lock" | "pdm.lock" | "bun.lock" | "bun.lockb" | "npm-shrinkwrap.json"
                        if !has_updater =>
                    {
                        return Err(FlowError::InvalidInput(format!(
                            "unsupported lockfile {}; provide --update-command to update it",
                            path.display()
                        )));
                    }
                    _ => {}
                }
            }
        }
        if !npm_locks.is_empty() {
            super::output(root, "npm", ["--version"])?;
        }
        if !pnpm_locks.is_empty() {
            super::output(root, "pnpm", ["--version"])?;
        }
        if !uv_locks.is_empty() {
            super::output(root, "uv", ["--version"])?;
        }
        Ok(Self { cargo, edits, npm_locks, pnpm_locks, yarn_locks, uv_locks })
    }

    pub fn apply_versions(&self, root: &Path, version: &str) -> Result<(), FlowError> {
        for workspace in &self.cargo {
            workspace.update(root, version)?;
        }
        for edit in &self.edits {
            fs::write(root.join(&edit.path), &edit.content)
                .map_err(|error| FlowError::InvalidInput(format!("{}: {error}", edit.path.display())))?;
        }
        Ok(())
    }

    pub fn update_locks(&self, root: &Path) -> Result<(), FlowError> {
        for directory in &self.npm_locks {
            run_command(
                &root.join(directory),
                "npm",
                ["install", "--package-lock-only", "--ignore-scripts", "--no-audit", "--no-fund"],
            )?;
        }
        for directory in &self.pnpm_locks {
            run_command(&root.join(directory), "pnpm", ["install", "--lockfile-only", "--ignore-scripts"])?;
        }
        for directory in &self.yarn_locks {
            let modules = temporary_yarn_modules()?;
            let result = run_command(
                &root.join(directory),
                "yarn",
                [
                    ffi::OsStr::new("install"),
                    ffi::OsStr::new("--ignore-scripts"),
                    ffi::OsStr::new("--non-interactive"),
                    ffi::OsStr::new("--modules-folder"),
                    modules.as_os_str(),
                ],
            );
            let cleanup = fs::remove_dir_all(&modules);
            result?;
            cleanup.map_err(|error| {
                FlowError::External(format!("cannot remove temporary Yarn modules directory: {error}"))
            })?;
        }
        for directory in &self.uv_locks {
            run_command(&root.join(directory), "uv", ["lock"])?;
        }
        Ok(())
    }
}

static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

fn temporary_yarn_modules() -> Result<PathBuf, FlowError> {
    let temporary = env::temp_dir();
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_nanos());
    let mut collision = None;
    for _ in 0..100 {
        let id = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        let path = temporary.join(format!("git-flow-yarn-{}-{nonce}-{id}", process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => collision = Some(error),
            Err(error) => {
                return Err(FlowError::External(format!("cannot create temporary Yarn modules directory: {error}")));
            }
        }
    }
    let detail = collision.map_or_else(|| "name collisions persisted".to_owned(), |error| error.to_string());
    Err(FlowError::External(format!("cannot create temporary Yarn modules directory after 100 attempts: {detail}")))
}

fn replace_version(item: &mut toml_edit::Item, version: &str) {
    let decor = item.as_value().map(|value| value.decor().clone());
    *item = value(version);
    if let (Some(decor), Some(value)) = (decor, item.as_value_mut()) {
        *value.decor_mut() = decor;
    }
}

fn read(root: &Path, path: &Path) -> Result<String, FlowError> {
    fs::read_to_string(root.join(path)).map_err(|error| FlowError::InvalidInput(format!("{}: {error}", path.display())))
}
