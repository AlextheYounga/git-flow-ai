use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use crate::{
    errors::FlowError,
    git::{self, ConfigScope, Repo},
};

#[derive(Clone, Copy)]
pub(crate) enum HookAction {
    Start,
    Finish,
    Publish,
    Track,
    Delete,
    Update,
}

impl HookAction {
    fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Finish => "finish",
            Self::Publish => "publish",
            Self::Track => "track",
            Self::Delete => "delete",
            Self::Update => "update",
        }
    }

    fn arguments(self, context: &HookContext) -> Vec<&str> {
        let arguments = [
            context.branch_name.as_str(),
            context.origin.as_str(),
            context.full_branch.as_str(),
            context.base_branch.as_str(),
        ];
        match self {
            Self::Start | Self::Update => arguments.to_vec(),
            Self::Finish | Self::Publish | Self::Track | Self::Delete => arguments[..3].to_vec(),
        }
    }
}

pub(crate) struct FilterContext {
    pub branch_type: String,
    pub branch_name: String,
    pub version: String,
    pub tag_message: String,
    pub base_branch: String,
    pub full_branch: String,
    pub origin: String,
}

pub(crate) struct HookContext {
    pub branch_type: String,
    pub branch_name: String,
    pub full_branch: String,
    pub base_branch: String,
    pub origin: String,
    pub version: String,
}

impl HookContext {
    pub(crate) fn for_topic_branch(
        branch_type: &str,
        branch_name: &str,
        full_branch: &str,
        base_branch: &str,
        origin: &str,
    ) -> Self {
        Self {
            branch_type: branch_type.to_owned(),
            branch_name: branch_name.to_owned(),
            full_branch: full_branch.to_owned(),
            base_branch: base_branch.to_owned(),
            origin: origin.to_owned(),
            version: matches!(branch_type, "release" | "hotfix")
                .then(|| branch_name.to_owned())
                .unwrap_or_default(),
        }
    }
}

pub(crate) fn run_tag_message_filter(
    repo: &Repo,
    context: &FilterContext,
) -> Result<String, FlowError> {
    let name = format!("filter-flow-{}-finish-tag-message", context.branch_type);
    let Some(path) = hook_path(repo, &name)? else {
        return Ok(context.tag_message.clone());
    };
    let environment = vec![
        ("BRANCH_TYPE".to_owned(), context.branch_type.clone()),
        ("BRANCH_NAME".to_owned(), context.branch_name.clone()),
        ("BASE_BRANCH".to_owned(), context.base_branch.clone()),
        ("ORIGIN".to_owned(), context.origin.clone()),
        ("BRANCH".to_owned(), context.full_branch.clone()),
        ("VERSION".to_owned(), context.version.clone()),
    ];
    let output = run_script(
        repo,
        &path,
        &[&context.version, &context.tag_message],
        &environment,
    )
    .map_err(|error| {
        FlowError::git(
            "run tag message filter",
            format!("tag message filter '{name}' failed: {error}"),
        )
    })?;
    if !output.status.success() {
        return Err(FlowError::git(
            "run tag message filter",
            format!(
                "tag message filter '{name}' failed: exit code {}: {}",
                exit_code(&output),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    let filtered = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(if filtered.is_empty() {
        context.tag_message.clone()
    } else {
        filtered
    })
}

pub(crate) fn run_version_filter(
    repo: &Repo,
    branch_type: &str,
    version: &str,
) -> Result<String, FlowError> {
    let name = format!("filter-flow-{branch_type}-start-version");
    let Some(path) = hook_path(repo, &name)? else {
        return Ok(version.to_owned());
    };
    let output = run_script(repo, &path, &[version], &[]).map_err(|error| {
        FlowError::git(
            "run version filter",
            format!("version filter '{name}' failed: {error}"),
        )
    })?;
    if !output.status.success() {
        return Err(FlowError::git(
            "run version filter",
            format!(
                "version filter '{name}' failed: exit code {}: {}",
                exit_code(&output),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    let filtered = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(if filtered.is_empty() {
        version.to_owned()
    } else {
        filtered
    })
}

pub(crate) fn with_hooks<T>(
    repo: &Repo,
    action: HookAction,
    context: HookContext,
    operation: impl FnOnce() -> Result<T, FlowError>,
) -> Result<T, FlowError> {
    run_pre_hook(repo, action, &context)?;
    let result = operation();
    let exit_code = if result.is_ok() { 0 } else { 1 };
    if let Some(output) = run_post_hook(repo, action, &context, exit_code) {
        print!("{output}");
    }
    result
}

pub(crate) fn run_pre_hook(
    repo: &Repo,
    action: HookAction,
    context: &HookContext,
) -> Result<(), FlowError> {
    let name = format!("pre-flow-{}-{}", context.branch_type, action.name());
    let Some(path) = hook_path(repo, &name)? else {
        return Ok(());
    };
    let args = action.arguments(context);
    let output =
        run_script(repo, &path, &args, &hook_environment(context, None)).map_err(|error| {
            FlowError::git("run pre-hook", format!("pre-hook '{name}' failed: {error}"))
        })?;
    if output.status.success() {
        return Ok(());
    }
    let detail = combined_output(&output);
    Err(FlowError::git(
        "run pre-hook",
        if detail.is_empty() {
            format!(
                "pre-hook '{name}' failed with exit code {}",
                exit_code(&output)
            )
        } else {
            format!(
                "pre-hook '{name}' failed with exit code {}:\n{detail}",
                exit_code(&output)
            )
        },
    ))
}

pub(crate) fn run_post_hook(
    repo: &Repo,
    action: HookAction,
    context: &HookContext,
    exit_code: i32,
) -> Option<String> {
    let name = format!("post-flow-{}-{}", context.branch_type, action.name());
    let path = hook_path(repo, &name).ok().flatten()?;
    let args = action.arguments(context);
    let output = run_script(
        repo,
        &path,
        &args,
        &hook_environment(context, Some(exit_code)),
    )
    .ok()?;
    Some(combined_output(&output))
}

fn hook_path(repo: &Repo, name: &str) -> Result<Option<PathBuf>, FlowError> {
    let hooks_dir = git::read_config(
        repo.work_tree(),
        "gitflow.path.hooks",
        &ConfigScope::Default,
    )
    .ok()
    .flatten()
    .filter(|path| !path.is_empty())
    .or_else(|| {
        git::read_config(repo.work_tree(), "core.hooksPath", &ConfigScope::Default)
            .ok()
            .flatten()
            .filter(|path| !path.is_empty())
    });
    let hooks_dir = match hooks_dir {
        Some(path) => {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                path
            } else {
                repo.work_tree().join(path)
            }
        }
        None => repo
            .common_git_dir()
            .map_err(|error| FlowError::git("locate Git hooks directory", error))?
            .join("hooks"),
    };
    let path = hooks_dir.join(name);
    match std::fs::metadata(&path) {
        Ok(metadata) if is_executable(&metadata) && metadata.is_file() => Ok(Some(path)),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(FlowError::git(
            "inspect Git hook",
            format!("{}: {error}", path.display()),
        )),
    }
}

fn run_script(
    repo: &Repo,
    path: &Path,
    args: &[&str],
    environment: &[(String, String)],
) -> Result<Output, String> {
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("sh");
        command.arg(path);
        command
    };
    #[cfg(not(windows))]
    let mut command = Command::new(path);

    command
        .args(args)
        .current_dir(repo.work_tree())
        .envs(environment.iter().map(|(key, value)| (key, value)));
    command
        .output()
        .map_err(|error| format!("could not execute {}: {error}", path.display()))
}

fn hook_environment(context: &HookContext, exit_code: Option<i32>) -> Vec<(String, String)> {
    let mut environment = vec![
        ("BRANCH".to_owned(), context.full_branch.clone()),
        ("BRANCH_NAME".to_owned(), context.branch_name.clone()),
        ("BRANCH_TYPE".to_owned(), context.branch_type.clone()),
        ("BASE_BRANCH".to_owned(), context.base_branch.clone()),
        ("ORIGIN".to_owned(), context.origin.clone()),
    ];
    if !context.version.is_empty() {
        environment.push(("VERSION".to_owned(), context.version.clone()));
    }
    if let Some(exit_code) = exit_code {
        environment.push(("EXIT_CODE".to_owned(), exit_code.to_string()));
    }
    environment
}

fn combined_output(output: &Output) -> String {
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    combined.push_str(&String::from_utf8_lossy(&output.stderr));
    combined
}

fn exit_code(output: &Output) -> i32 {
    output.status.code().unwrap_or(1)
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;

    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &std::fs::Metadata) -> bool {
    true
}
