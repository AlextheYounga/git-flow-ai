use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{self, Command, ExitStatus, Stdio},
};

use crate::{
    authorship,
    coordination::{messages, notice},
    errors::FlowError,
    git::Repo,
    note_reminders,
};

pub(crate) const AUTHORSHIP_MARKER: &str = "# git-flow authorship hook";
pub(crate) const COORDINATION_MARKER: &str = "# git-flow coordination hook";

#[derive(Clone, Copy)]
pub(crate) struct HookSpec {
    pub name: &'static str,
    pub backup_name: &'static str,
    pub marker: &'static str,
    pub script: &'static str,
}

pub(crate) const COMMIT_MSG: HookSpec = HookSpec {
    name: "commit-msg",
    backup_name: "commit-msg.pre-git-flow",
    marker: AUTHORSHIP_MARKER,
    script: include_str!("git_hooks/commit-msg.sh"),
};

pub(crate) const POST_COMMIT: HookSpec = HookSpec {
    name: "post-commit",
    backup_name: "post-commit.pre-git-flow",
    marker: AUTHORSHIP_MARKER,
    script: include_str!("git_hooks/post-commit.sh"),
};

pub(crate) const PRE_PUSH: HookSpec = HookSpec {
    name: "pre-push",
    backup_name: "pre-push.pre-git-flow",
    marker: AUTHORSHIP_MARKER,
    script: include_str!("git_hooks/pre-push.sh"),
};

pub(crate) const COORDINATION_PRE_COMMIT: HookSpec = HookSpec {
    name: "pre-commit",
    backup_name: "pre-commit.pre-git-flow-coordination",
    marker: COORDINATION_MARKER,
    script: include_str!("git_hooks/pre-commit-coordination.sh"),
};

pub(crate) const AUTHORSHIP_HOOKS: [HookSpec; 3] = [COMMIT_MSG, POST_COMMIT, PRE_PUSH];

pub(crate) fn executable_record_path(hook_path: &Path) -> PathBuf {
    let mut path = hook_path.as_os_str().to_os_string();
    path.push(".git-flow-executable");
    PathBuf::from(path)
}

pub(crate) fn install_hook(hooks_dir: &Path, spec: &HookSpec, executable: &Path) -> Result<(), String> {
    fs::create_dir_all(hooks_dir).map_err(|error| format!("create hooks directory: {error}"))?;
    let hook_path = hooks_dir.join(spec.name);
    if hook_path.exists() {
        let existing = fs::read_to_string(&hook_path).unwrap_or_default();
        if !existing.contains(spec.marker) {
            let backup = hooks_dir.join(spec.backup_name);
            if backup.exists() {
                return Err(format!(
                    "cannot preserve existing {} hook: {} already exists",
                    spec.name,
                    backup.display()
                ));
            }
            fs::rename(&hook_path, &backup)
                .map_err(|error| format!("preserve existing {} hook: {error}", spec.name))?;
        }
    }
    let record = executable_record_path(&hook_path);
    let mut recorded = executable.to_string_lossy().into_owned();
    recorded.push('\n');
    fs::write(&record, recorded)
        .map_err(|error| format!("record git-flow executable for {} hook: {error}", spec.name))?;
    fs::write(&hook_path, spec.script).map_err(|error| format!("write {} hook: {error}", spec.name))?;
    set_executable(&hook_path, spec.name)
}

pub(crate) fn remove_executable_record(hook_path: &Path) {
    let _ = fs::remove_file(executable_record_path(hook_path));
}

fn set_executable(path: &Path, name: &str) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| format!("inspect {name} hook: {error}"))?;
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o111);
    }
    fs::set_permissions(path, permissions).map_err(|error| format!("make {name} hook executable: {error}"))
}

/// Run the Git hook entrypoint selected by the embedded launcher scripts. The
/// launcher passes the behavior kind and the backup name of the hook it chains,
/// so a new installed hook only needs a static asset, a [`HookSpec`], and an
/// arm here.
pub(crate) fn run(kind: &str, backup_name: &str, hook_path: &Path, args: &[OsString]) -> Result<u8, FlowError> {
    match kind {
        "commit-msg" => Ok(run_commit_msg(backup_name, hook_path, args)),
        "post-commit" => Ok(run_post_commit(backup_name, hook_path, args)),
        "pre-commit-coordination" => Ok(run_pre_commit_coordination(backup_name, hook_path, args)),
        "pre-push" => run_pre_push(backup_name, hook_path, args),
        _ => Err(FlowError::InvalidInput(format!("unknown Git hook: {kind}"))),
    }
}

fn run_commit_msg(backup_name: &str, hook_path: &Path, args: &[OsString]) -> u8 {
    if let Some(code) = chain_original(&original_hook_path(backup_name, hook_path), args, None) {
        return code;
    }
    if let Some(message_file) = args.first() {
        let _ = authorship::apply_commit_msg_hook(Path::new(message_file));
    }
    if let Some(reminder) = note_reminders::commit_hook_reminder() {
        println!("{reminder}");
    }
    notify_after_commit();
    0
}

fn run_post_commit(backup_name: &str, hook_path: &Path, args: &[OsString]) -> u8 {
    if let Some(code) = chain_original(&original_hook_path(backup_name, hook_path), args, None) {
        return code;
    }
    let _ = authorship::record_commit_hook();
    0
}

fn run_pre_commit_coordination(backup_name: &str, hook_path: &Path, args: &[OsString]) -> u8 {
    if let Some(code) = chain_original(&original_hook_path(backup_name, hook_path), args, None) {
        return code;
    }
    notify_after_commit();
    0
}

fn run_pre_push(backup_name: &str, hook_path: &Path, args: &[OsString]) -> Result<u8, FlowError> {
    let input = PrePushInput::capture()?;
    if let Some(code) = chain_original(&original_hook_path(backup_name, hook_path), args, Some(&input.path)) {
        return Ok(code);
    }
    let content =
        fs::read_to_string(&input.path).map_err(|error| FlowError::External(format!("read pre-push refs: {error}")))?;
    messages::guard_local_push(&content).map_err(FlowError::External)?;
    Ok(0)
}

fn notify_after_commit() {
    let Ok(directory) = env::current_dir() else {
        return;
    };
    let Ok(repo) = Repo::open(&directory) else {
        return;
    };
    notice::after_commit(&repo);
}

fn original_hook_path(backup_name: &str, hook_path: &Path) -> PathBuf {
    let parent = hook_path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    parent.join(backup_name)
}

fn chain_original(original: &Path, args: &[OsString], stdin: Option<&Path>) -> Option<u8> {
    if !is_executable(original) {
        return None;
    }
    let mut command = Command::new(original);
    command.args(args);
    if let Some(input) = stdin {
        match fs::File::open(input) {
            Ok(file) => {
                command.stdin(Stdio::from(file));
            }
            Err(error) => {
                eprintln!("{}: {error}", input.display());
                return Some(1);
            }
        }
    }
    match command.status() {
        Ok(status) if status.success() => None,
        Ok(status) => Some(exit_code(status)),
        Err(error) => {
            eprintln!("{}: {error}", original.display());
            Some(spawn_error_code(&error))
        }
    }
}

fn exit_code(status: ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return u8::try_from(code).unwrap_or(1);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return u8::try_from(128 + signal).unwrap_or(1);
        }
    }
    1
}

fn spawn_error_code(error: &io::Error) -> u8 {
    match error.kind() {
        io::ErrorKind::NotFound => 127,
        io::ErrorKind::PermissionDenied => 126,
        _ => 1,
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        true
    }
}

struct PrePushInput {
    path: PathBuf,
}

impl PrePushInput {
    fn capture() -> Result<Self, FlowError> {
        let path = env::temp_dir().join(format!("git-flow-pre-push.{}", process::id()));
        let mut file = fs::File::create(&path)
            .map_err(|error| FlowError::External(format!("create pre-push input {}: {error}", path.display())))?;
        io::copy(&mut io::stdin().lock(), &mut file)
            .map_err(|error| FlowError::External(format!("read pre-push refs: {error}")))?;
        Ok(Self { path })
    }
}

impl Drop for PrePushInput {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
