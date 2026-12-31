mod cargo;
mod cli;
mod history;
mod manifests;
mod version;

use std::{
    collections::HashSet,
    ffi::OsStr,
    path::{Component, Path, PathBuf},
    process::Command,
};

use clap::{ArgMatches, Command as ClapCommand};

use crate::{
    config::{self, BranchConfig},
    errors::FlowError,
    git::Repo,
};

use super::{finish, start};

pub enum VersionSelection {
    Explicit(String),
    Patch,
    Minor,
    Major,
}

pub(super) fn command() -> ClapCommand {
    cli::command()
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let directory = std::env::current_dir()
        .map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
    if !config::is_initialized(&directory)
        .map_err(|error| FlowError::git("check if git-flow is initialized", error))?
    {
        return Err(FlowError::NotInitialized);
    }
    let config = config::load_config(&directory)
        .map_err(|error| FlowError::git("load configuration", error))?;
    let branch_config = config
        .branches
        .get("release")
        .filter(|branch| branch.branch_type == "topic")
        .ok_or_else(|| {
            FlowError::InvalidInput("release topic type is not configured".to_owned())
        })?;

    let start_point = if branch_config.start_point.is_empty() {
        branch_config.parent.as_str()
    } else {
        branch_config.start_point.as_str()
    };
    let current = repo
        .current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?
        .filter(|branch| !branch.is_empty() && branch != "HEAD")
        .ok_or_else(|| FlowError::git("get current branch", "no current branch"))?;
    if current != start_point {
        return Err(FlowError::InvalidInput(format!(
            "release ship must be run from the release start point branch '{start_point}' (currently on '{current}')"
        )));
    }

    let selection = version_selection(matches)?;
    if let VersionSelection::Explicit(version) = &selection {
        semver::Version::parse(version).map_err(|error| {
            FlowError::InvalidInput(format!("invalid release version: {error}"))
        })?;
    }
    if !repo
        .status_porcelain()
        .map_err(|error| FlowError::git("check working tree status", error))?
        .is_empty()
    {
        return Err(FlowError::InvalidInput(
            "the working tree must be clean before starting a release".to_owned(),
        ));
    }
    let original_head = repo
        .head_commit()
        .map_err(|error| FlowError::git("resolve current commit", error))?;
    let files = repo
        .tracked_files()
        .map_err(|error| FlowError::git("list tracked files", error))?;
    let exclusions: Vec<PathBuf> = matches
        .get_many::<String>("exclude")
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .collect();
    let excluded = resolve_exclusions(&files, &exclusions)?;
    let version = match selection {
        VersionSelection::Explicit(version) => version,
        selection => version::infer(&repo, &files, &excluded, selection)?,
    };

    ensure_branch_available(&repo, branch_config, &version)?;
    ensure_tag_available(&repo, branch_config, &version)?;

    let updater = matches
        .get_one::<String>("update-command")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    if let Some(path) = &updater
        && !repo.work_tree().join(path).is_file()
    {
        return Err(FlowError::InvalidInput(format!(
            "update command not found: {}",
            path.display()
        )));
    }

    let plan = manifests::Plan::prepare(
        repo.work_tree(),
        &files,
        &excluded,
        &version,
        updater.is_some(),
    )?;
    if !repo
        .status_porcelain()
        .map_err(|error| FlowError::git("check working tree status", error))?
        .is_empty()
    {
        return Err(FlowError::InvalidInput(
            "preflight changed the working tree; inspect it before retrying".to_owned(),
        ));
    }

    let fetch = matches.get_flag("fetch");
    let push = matches.get_flag("push");
    let started = start::run_with_request(
        "release",
        start::StartRequest {
            name: version.clone(),
            base: None,
            fetch: Some(fetch),
            note: Some(false),
            worktree: Some(false),
            worktree_path: String::new(),
            no_cd: true,
            quiet: true,
        },
    )
    .map_err(|error| {
        FlowError::External(format!(
            "{error}\nRelease start may have changed Git state; inspect it before retrying."
        ))
    })?;

    ship_started_release(
        &repo,
        branch_config,
        &started,
        &version,
        &plan,
        updater.as_deref(),
        &original_head,
        fetch,
        push,
    )
    .map_err(|error| {
        FlowError::External(format!(
            "{error}\nRelease may be partially completed; inspect Git status and release branches before continuing. No rollback was attempted."
        ))
    })
}

#[allow(clippy::too_many_arguments)]
fn ship_started_release(
    repo: &Repo,
    branch_config: &BranchConfig,
    started: &start::StartedBranch,
    version: &str,
    plan: &manifests::Plan,
    updater: Option<&Path>,
    original_head: &str,
    fetch: bool,
    push: bool,
) -> Result<(), FlowError> {
    if repo
        .head_commit()
        .map_err(|error| FlowError::git("resolve current commit", error))?
        != original_head
    {
        return Err(FlowError::InvalidInput(
            "release was started from a different commit than the checked-out version; no version updates were applied".to_owned(),
        ));
    }
    if !repo
        .status_porcelain()
        .map_err(|error| FlowError::git("check working tree status", error))?
        .is_empty()
    {
        return Err(FlowError::InvalidInput(
            "working tree changed while starting the release; no version updates were applied"
                .to_owned(),
        ));
    }
    if started.short_name != version {
        ensure_tag_available(repo, branch_config, &started.short_name)?;
    }

    plan.apply_versions(repo.work_tree(), version)?;
    if let Some(path) = updater {
        run_command(
            repo.work_tree(),
            repo.work_tree().join(path),
            [OsStr::new(version)],
        )?;
    }
    plan.update_locks(repo.work_tree())?;

    if !repo
        .status_porcelain()
        .map_err(|error| FlowError::git("check working tree status", error))?
        .is_empty()
    {
        repo.add_all()
            .map_err(|error| FlowError::git("stage release changes", error))?;
        repo.commit_with_message(&format!("build: bump version to {version}"))
            .map_err(|error| FlowError::git("commit release version", error))?;
    }

    finish::run_with_request(finish::FinishRequest {
        branch_type: "release",
        branch_name: &started.full_branch_name,
        fetch,
        push,
    })
}

fn version_selection(matches: &ArgMatches) -> Result<VersionSelection, FlowError> {
    let version = matches.get_one::<String>("version");
    let patch = matches.get_flag("patch");
    let minor = matches.get_flag("minor");
    let major = matches.get_flag("major");
    match (version, patch, minor, major) {
        (Some(version), false, false, false) => Ok(VersionSelection::Explicit(version.clone())),
        (None, true, false, false) => Ok(VersionSelection::Patch),
        (None, false, true, false) => Ok(VersionSelection::Minor),
        (None, false, false, true) => Ok(VersionSelection::Major),
        _ => Err(FlowError::InvalidInput(
            "choose exactly one release version or version flag".to_owned(),
        )),
    }
}

fn resolve_exclusions(
    files: &[PathBuf],
    exclusions: &[PathBuf],
) -> Result<HashSet<PathBuf>, FlowError> {
    let mut excluded = HashSet::new();
    for path in exclusions {
        if path.as_os_str().is_empty()
            || path
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(FlowError::InvalidInput(format!(
                "exclude must be a repository-relative file path: {}",
                path.display()
            )));
        }
        if !files.contains(path) {
            return Err(FlowError::InvalidInput(format!(
                "excluded file is not tracked: {}",
                path.display()
            )));
        }
        excluded.insert(path.clone());
    }
    Ok(excluded)
}

fn ensure_branch_available(
    repo: &Repo,
    branch_config: &BranchConfig,
    version: &str,
) -> Result<(), FlowError> {
    let branch = format!("{}{version}", branch_config.prefix);
    if repo
        .branch_exists(&branch)
        .map_err(|error| FlowError::git("check release branch", error))?
    {
        return Err(FlowError::BranchExists(branch));
    }
    Ok(())
}

fn ensure_tag_available(
    repo: &Repo,
    branch_config: &BranchConfig,
    version: &str,
) -> Result<(), FlowError> {
    if !branch_config.tag {
        return Ok(());
    }
    let tag = format!("{}{version}", branch_config.tag_prefix);
    if repo
        .tag_exists(&tag)
        .map_err(|error| FlowError::git("check release tag", error))?
    {
        return Err(FlowError::InvalidInput(format!(
            "tag '{tag}' already exists; choose a different release version"
        )));
    }
    Ok(())
}

pub(super) fn output<I, S>(
    root: &Path,
    program: impl AsRef<OsStr>,
    args: I,
) -> Result<String, FlowError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let result = Command::new(&program)
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| {
            FlowError::External(format!(
                "could not run {}: {error}",
                program.as_ref().to_string_lossy()
            ))
        })?;
    if !result.status.success() {
        return Err(FlowError::External(format!(
            "{} failed: {}",
            program.as_ref().to_string_lossy(),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    String::from_utf8(result.stdout).map_err(|_| {
        FlowError::External(format!(
            "{} returned non-UTF-8 output",
            program.as_ref().to_string_lossy()
        ))
    })
}

pub(super) fn run_command<I, S>(
    root: &Path,
    program: impl AsRef<OsStr>,
    args: I,
) -> Result<(), FlowError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let status = Command::new(&program)
        .args(args)
        .current_dir(root)
        .status()
        .map_err(|error| {
            FlowError::External(format!(
                "could not run {}: {error}",
                program.as_ref().to_string_lossy()
            ))
        })?;
    if !status.success() {
        return Err(FlowError::External(format!(
            "{} failed with {status}",
            program.as_ref().to_string_lossy()
        )));
    }
    Ok(())
}
