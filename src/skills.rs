use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use rust_embed::RustEmbed;

use crate::{errors::FlowError, git::Repo};

/// The `skills/` directory embedded into the binary. Each top-level directory
/// holding a `SKILL.md` is one skill; other files in that directory are its
/// supporting references, which the agent reads only when `SKILL.md` directs
/// it to.
#[derive(RustEmbed)]
#[folder = "skills/"]
struct BundledSkills;

/// One file inside a skill directory, keyed by its path relative to the skill
/// root (for example `SKILL.md` or `references/recall.md`).
pub(crate) struct SkillFile {
    pub path: String,
    pub content: String,
}

/// A bundled agent skill and the files that make up its directory.
pub(crate) struct Skill {
    pub name: String,
    pub files: Vec<SkillFile>,
}

impl Skill {
    /// The entry document an agent loads when it invokes the skill.
    fn document(&self) -> &str {
        self.files.iter().find(|file| file.path == "SKILL.md").map_or("", |file| file.content.as_str())
    }
}

/// Every bundled skill, alphabetically ordered for stable output. OpenCode
/// does not search inside a skill directory for more skills, so each
/// top-level directory with a `SKILL.md` is exactly one skill.
pub(crate) fn all() -> Vec<Skill> {
    let mut grouped: BTreeMap<String, Vec<SkillFile>> = BTreeMap::new();
    for entry in BundledSkills::iter() {
        let path = entry.as_ref();
        let Some((name, relative)) = path.split_once('/') else {
            continue;
        };
        if name.is_empty() || relative.is_empty() {
            continue;
        }
        let Some(file) = BundledSkills::get(path) else {
            continue;
        };
        grouped
            .entry(name.to_owned())
            .or_default()
            .push(SkillFile { path: relative.to_owned(), content: String::from_utf8_lossy(&file.data).into_owned() });
    }
    grouped
        .into_iter()
        .filter_map(|(name, mut files)| {
            files.sort_by(|left, right| left.path.cmp(&right.path));
            let has_document = files.iter().any(|file| file.path == "SKILL.md");
            has_document.then_some(Skill { name, files })
        })
        .collect()
}

pub(crate) fn find(name: &str) -> Option<Skill> {
    all().into_iter().find(|skill| skill.name == name)
}

pub(crate) fn names() -> Vec<String> {
    all().into_iter().map(|skill| skill.name).collect()
}

/// Where a skill installation lands: the user's global agent directory, or the
/// current worktree so a repository can commit and share its own copies.
#[derive(Clone, Copy)]
pub(crate) enum Target {
    Global,
    Local,
}

/// What `install` did with one skill entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Installed,
    Replaced,
    UpToDate,
    KeptExisting,
}

/// Whether an installed skill matches the bundle, for `skills list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    UpToDate,
    Differs,
    Missing,
}

/// Resolve the directory that holds `<skill-name>/SKILL.md` for a target.
pub(crate) fn target_directory(target: Target, repo: Option<&Repo>) -> Result<PathBuf, FlowError> {
    match target {
        Target::Global => {
            let home = env::home_dir().ok_or_else(|| {
                FlowError::External("cannot determine the home directory for the global agent skills".to_owned())
            })?;
            Ok(home.join(".agents").join("skills"))
        }
        Target::Local => {
            let repo = repo.ok_or(FlowError::NotRepository)?;
            Ok(repo.work_tree().join(".agents").join("skills"))
        }
    }
}

/// Install the named skills into `directory`. An entry that already exists is
/// left untouched unless `force` is given; `force` replaces the whole entry
/// (a symlink, file, or directory) with a fresh copy of the bundled skill.
pub(crate) fn install(directory: &Path, names: &[String], force: bool) -> Result<Vec<(String, Outcome)>, FlowError> {
    let mut outcomes = Vec::with_capacity(names.len());
    for name in names {
        let skill = find(name).ok_or_else(|| FlowError::InvalidInput(format!("unknown skill '{name}'")))?;
        let outcome = install_skill(directory, &skill, force)?;
        outcomes.push((skill.name, outcome));
    }
    Ok(outcomes)
}

/// Report whether each bundled skill is installed, differs, or is missing.
pub(crate) fn statuses(directory: &Path) -> Result<Vec<(String, Status)>, FlowError> {
    all()
        .into_iter()
        .map(|skill| {
            let entry = directory.join(&skill.name);
            let status = match fs::symlink_metadata(&entry) {
                Err(_) => Status::Missing,
                Ok(metadata) if !metadata.is_dir() => Status::Differs,
                Ok(_) if matches_bundle(&entry, &skill) => Status::UpToDate,
                Ok(_) => Status::Differs,
            };
            Ok((skill.name, status))
        })
        .collect()
}

/// Human-readable report shared by `skills add` and `init`.
pub(crate) fn install_report(outcomes: &[(String, Outcome)], directory: &Path) -> String {
    let mut report = format!("Skills directory: {}\n", directory.display());
    for (name, outcome) in outcomes {
        let line = match outcome {
            Outcome::Installed => format!("installed: {name}"),
            Outcome::Replaced => format!("replaced: {name}"),
            Outcome::UpToDate => format!("up to date: {name}"),
            Outcome::KeptExisting => format!("kept existing: {name} (--force to refresh)"),
        };
        report.push_str(&line);
        report.push('\n');
    }
    report
}

/// Human-readable listing for `skills list`.
pub(crate) fn list_report(statuses: &[(String, Status)], directory: &Path) -> String {
    let mut report = format!("Skills directory: {}\n", directory.display());
    let widest = statuses.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    for (name, status) in statuses {
        let description = find(name).map_or_else(String::new, |skill| description(skill.document()));
        let status = match status {
            Status::UpToDate => "up to date",
            Status::Differs => "differs",
            Status::Missing => "missing",
        };
        report.push_str(&format!("{name:<width$}  {status:<10}  {description}\n", width = widest));
    }
    report
}

fn install_skill(directory: &Path, skill: &Skill, force: bool) -> Result<Outcome, FlowError> {
    let entry = directory.join(&skill.name);
    let metadata = match fs::symlink_metadata(&entry) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(install_error(&skill.name, &error)),
    };

    let Some(metadata) = metadata else {
        write_skill(directory, skill)?;
        return Ok(Outcome::Installed);
    };

    if !metadata.is_dir() {
        // A symlink or a plain file: never write through it; with --force
        // remove the link itself and lay down an owned directory instead.
        if !force {
            return Ok(Outcome::KeptExisting);
        }
        fs::remove_file(&entry).map_err(|error| install_error(&skill.name, &error))?;
        write_skill(directory, skill)?;
        return Ok(Outcome::Replaced);
    }

    if matches_bundle(&entry, skill) {
        return Ok(Outcome::UpToDate);
    }
    if !force {
        return Ok(Outcome::KeptExisting);
    }
    fs::remove_dir_all(&entry).map_err(|error| install_error(&skill.name, &error))?;
    write_skill(directory, skill)?;
    Ok(Outcome::Replaced)
}

fn write_skill(directory: &Path, skill: &Skill) -> Result<(), FlowError> {
    let entry = directory.join(&skill.name);
    for file in &skill.files {
        let path = entry.join(&file.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| install_error(&skill.name, &error))?;
        }
        fs::write(&path, &file.content).map_err(|error| install_error(&skill.name, &error))?;
    }
    Ok(())
}

/// True when the installed directory contains exactly the bundled files with
/// matching content, so `list` reports added, missing, or edited files rather
/// than trusting only `SKILL.md`.
fn matches_bundle(entry: &Path, skill: &Skill) -> bool {
    let mut installed = Vec::new();
    if !collect_files(entry, entry, &mut installed) {
        return false;
    }
    installed.sort();
    let expected: Vec<&str> = skill.files.iter().map(|file| file.path.as_str()).collect();
    if installed.len() != expected.len() || installed.iter().zip(&expected).any(|(path, expected)| path != expected) {
        return false;
    }
    skill
        .files
        .iter()
        .all(|file| fs::read(entry.join(&file.path)).is_ok_and(|content| content == file.content.as_bytes()))
}

fn collect_files(root: &Path, directory: &Path, collected: &mut Vec<String>) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            return false;
        };
        if file_type.is_dir() {
            if !collect_files(root, &path, collected) {
                return false;
            }
        } else if file_type.is_file() {
            let Ok(relative) = path.strip_prefix(root) else {
                return false;
            };
            collected.push(relative.to_string_lossy().replace('\\', "/"));
        } else {
            // A symlink or special file inside a skill directory is not part
            // of the bundle.
            return false;
        }
    }
    true
}

fn install_error(name: &str, error: &Error) -> FlowError {
    FlowError::git("install agent skill", format!("skill '{name}': {error}"))
}

/// The `description` value of a skill's YAML frontmatter, with block scalars
/// folded to a single line. Returns an empty string when there is none.
pub(crate) fn description(content: &str) -> String {
    let mut lines = content.lines();
    for line in lines.by_ref() {
        if line.trim() == "---" {
            break;
        }
    }

    let mut folded = Vec::new();
    let mut in_description = false;
    for line in lines {
        let trimmed = line.trim_end();
        if trimmed == "---" {
            break;
        }
        if let Some(value) = trimmed.strip_prefix("description:") {
            in_description = true;
            folded.clear();
            let value = value.trim();
            if !value.is_empty() && !matches!(value, ">" | ">-" | "|" | "|-") {
                folded.push(value.to_owned());
            }
        } else if in_description {
            if line.starts_with(' ') || line.starts_with('\t') {
                folded.push(line.trim().to_owned());
            } else if !trimmed.is_empty() {
                break;
            }
        }
    }
    folded.join(" ")
}
