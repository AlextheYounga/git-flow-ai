use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::PathBuf,
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{authorship::AuthorRecord, git::Repo, prompts::PromptRecord};

const STATE_VERSION: u32 = 1;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct PendingCapture {
    pub version: u32,
    #[serde(default)]
    pub operation_token: Option<String>,
    #[serde(default)]
    pub author: Option<AuthorRecord>,
    #[serde(default)]
    pub prompts: Vec<PromptRecord>,
}

impl PendingCapture {
    pub(crate) fn empty(operation_token: Option<String>) -> Self {
        Self { version: STATE_VERSION, operation_token, author: None, prompts: Vec::new() }
    }

    pub(crate) fn has_data(&self) -> bool {
        self.author.is_some() || !self.prompts.is_empty()
    }
}

fn state_dir(repo: &Repo) -> PathBuf {
    repo.git_dir().join("gitflow").join("commit-provenance")
}

fn state_path(repo: &Repo) -> PathBuf {
    state_dir(repo).join("pending.json")
}

fn ensure_dir(repo: &Repo) -> Result<PathBuf, String> {
    let directory = state_dir(repo);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("create commit provenance state directory {}: {error}", directory.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&directory, fs::Permissions::from_mode(0o700));
    }
    Ok(directory)
}

pub(crate) fn clear(repo: &Repo) {
    let _ = fs::remove_file(state_path(repo));
}

pub(crate) fn read(repo: &Repo) -> Option<PendingCapture> {
    let contents = fs::read_to_string(state_path(repo)).ok()?;
    let state: PendingCapture = serde_json::from_str(&contents).ok()?;
    (state.version == STATE_VERSION).then_some(state)
}

pub(crate) fn write(repo: &Repo, state: &PendingCapture) -> Result<(), String> {
    if state.version != STATE_VERSION {
        return Err("unsupported commit provenance state version".to_owned());
    }
    let encoded = serde_json::to_vec(state).map_err(|error| format!("encode commit provenance state: {error}"))?;
    let directory = ensure_dir(repo)?;
    let temporary = directory.join(format!(
        ".pending.{}.{}.{}.tmp",
        process::id(),
        monotonic_nanos(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temporary)
        .map_err(|error| format!("create commit provenance state {}: {error}", temporary.display()))?;
    if let Err(error) = file.write_all(&encoded) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("write commit provenance state {}: {error}", temporary.display()));
    }
    drop(file);
    let target = state_path(repo);
    if let Err(error) = fs::rename(&temporary, &target) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("install commit provenance state {}: {error}", target.display()));
    }
    Ok(())
}

/// Atomically take ownership of the pending state so only one post-commit
/// process can consume it, even if another commit starts immediately.
pub(crate) fn take(repo: &Repo) -> Option<PendingCapture> {
    let source = state_path(repo);
    let directory = state_dir(repo);
    let consumed = directory.join(format!(
        ".consumed.{}.{}.{}.json",
        process::id(),
        monotonic_nanos(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    match fs::rename(&source, &consumed) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(_) => return None,
    }
    let contents = fs::read_to_string(&consumed).ok();
    let _ = fs::remove_file(&consumed);
    let contents = contents?;
    let state: PendingCapture = serde_json::from_str(&contents).ok()?;
    (state.version == STATE_VERSION).then_some(state)
}

fn monotonic_nanos() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_nanos())
}

struct ProcessStat {
    pid: u32,
    ppid: u32,
    starttime: String,
    comm: String,
}

#[cfg(target_os = "linux")]
fn read_process_stat(pid: u32) -> Option<ProcessStat> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let comm = stat.get(open + 1..close)?.to_owned();
    let parsed_pid = stat.get(..open)?.trim().parse::<u32>().ok()?;
    let fields: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    let ppid = fields.get(1)?.parse::<u32>().ok()?;
    let starttime = (*fields.get(19)?).to_owned();
    Some(ProcessStat { pid: parsed_pid, ppid, starttime, comm })
}

#[cfg(target_os = "linux")]
fn is_git_process(pid: u32, comm: &str) -> bool {
    if comm == "git" || comm.starts_with("git-") {
        return true;
    }
    fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        .is_some_and(|name| name == "git" || name.starts_with("git-"))
}

/// The invoking Git process identity (pid, start time, boot id) is a robust
/// same-invocation link between hook stages on Linux: pid reuse cannot match
/// the same start time within a boot, and the boot id prevents stale state
/// from a previous boot from matching. Other platforms have no portable link,
/// so they return `None` and rely on prepared content binding.
#[cfg(target_os = "linux")]
pub(crate) fn process_token() -> Option<String> {
    let boot_id = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?.trim().to_owned();
    let mut pid = read_process_stat(process::id())?.ppid;
    for _ in 0..16 {
        if pid <= 1 {
            break;
        }
        let Some(stat) = read_process_stat(pid) else {
            break;
        };
        if stat.pid != pid {
            break;
        }
        if is_git_process(pid, &stat.comm) {
            return Some(format!("{pid}:{}:{boot_id}", stat.starttime));
        }
        pid = stat.ppid;
    }
    None
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn process_token() -> Option<String> {
    None
}
