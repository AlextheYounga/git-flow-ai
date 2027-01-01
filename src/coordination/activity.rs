use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    process as std_process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::git::{Repo, output_in_worktree, same_path};

use super::now_seconds;

mod agents;
mod claude;
mod codex;
mod pi;
mod process;
mod store;

pub(crate) const ACTIVITY_WINDOW_SECONDS: i64 = 15;
pub(crate) const CACHE_TTL_SECONDS: i64 = 5;

const CACHE_VERSION: u32 = 2;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct WorktreeActivity {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_activity_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_activity_source: Option<String>,
    #[serde(default)]
    pub agents: Vec<AgentObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct AgentObservation {
    pub harness: String,
    pub evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workdir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

#[derive(Debug)]
pub(super) struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct ActivityCache {
    version: u32,
    scanned_at: i64,
    worktree_paths: Vec<String>,
    worktrees: Vec<CachedWorktree>,
}

#[derive(Debug, Deserialize, Serialize)]
struct CachedWorktree {
    path: String,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    recent_activity_at: Option<i64>,
    #[serde(default)]
    recent_activity_source: Option<String>,
    #[serde(default)]
    agents: Vec<AgentObservation>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    git_snapshot: Option<String>,
}

/// Detect worktree and agent activity without consulting participant registrations.
pub(crate) fn detect(repo: &Repo) -> Result<Vec<WorktreeActivity>, String> {
    let mut worktrees = repo
        .list_worktrees()?
        .into_iter()
        .map(|entry| Worktree { path: entry.path, branch: (!entry.branch.is_empty()).then_some(entry.branch) })
        .collect::<Vec<_>>();
    worktrees.sort_by(|left, right| left.path.cmp(&right.path));
    let paths = worktree_paths(&worktrees);
    let mut now = now_seconds();

    let Some((cache_path, lock_path)) = cache_paths(repo) else {
        let scanned = scan(&worktrees, &paths, now, None);
        return Ok(materialize(&scanned, now_seconds()));
    };
    let previous = read_cache(&cache_path).filter(|cache| cache_matches(cache, &paths));
    now = now_seconds();
    if let Some(cache) = previous.as_ref().filter(|cache| cache_is_fresh(cache, now)) {
        return Ok(materialize(cache, now_seconds()));
    }

    let Some(lock) = lock_cache(&lock_path) else {
        let scanned = scan(&worktrees, &paths, now, previous.as_ref());
        return Ok(materialize(&scanned, now_seconds()));
    };

    // Another scanner may have refreshed the cache while this one waited.
    now = now_seconds();
    let locked_previous = read_cache(&cache_path).filter(|cache| cache_matches(cache, &paths));
    if let Some(cache) = locked_previous.as_ref().filter(|cache| cache_is_fresh(cache, now)) {
        let _ = File::unlock(&lock);
        return Ok(materialize(cache, now_seconds()));
    }

    let scanned = scan(&worktrees, &paths, now, locked_previous.as_ref());
    let _ = write_cache(&cache_path, &scanned);
    let _ = File::unlock(&lock);
    Ok(materialize(&scanned, now_seconds()))
}

fn worktree_paths(worktrees: &[Worktree]) -> Vec<String> {
    worktrees.iter().map(|worktree| worktree.path.to_string_lossy().into_owned()).collect()
}

fn cache_paths(repo: &Repo) -> Option<(PathBuf, PathBuf)> {
    let directory = repo.common_git_dir().ok()?.join("gitflow");
    Some((directory.join("activity.json"), directory.join("activity.lock")))
}

fn read_cache(path: &Path) -> Option<ActivityCache> {
    let contents = fs::read_to_string(path).ok()?;
    let cache: ActivityCache = serde_json::from_str(&contents).ok()?;
    (cache.version == CACHE_VERSION).then_some(cache)
}

fn cache_matches(cache: &ActivityCache, paths: &[String]) -> bool {
    cache.version == CACHE_VERSION
        && cache.worktree_paths == paths
        && cache.worktrees.len() == paths.len()
        && cache.worktrees.iter().zip(paths).all(|(worktree, path)| worktree.path == *path)
}

fn cache_is_fresh(cache: &ActivityCache, now: i64) -> bool {
    cache.scanned_at >= now.saturating_sub(CACHE_TTL_SECONDS) && cache.scanned_at <= now
}

fn in_activity_window(timestamp: i64, now: i64) -> bool {
    timestamp >= now.saturating_sub(ACTIVITY_WINDOW_SECONDS) && timestamp <= now
}

fn lock_cache(path: &Path) -> Option<File> {
    fs::create_dir_all(path.parent()?).ok()?;
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).ok()?;
    File::lock(&file).ok()?;
    Some(file)
}

fn write_cache(path: &Path, cache: &ActivityCache) -> Result<(), String> {
    let encoded = serde_json::to_vec(cache).map_err(|error| format!("encode activity cache: {error}"))?;
    let file_name = path.file_name().and_then(|name| name.to_str()).unwrap_or("activity.json");
    let temporary = path.with_file_name(format!(
        ".{file_name}.{}.{}.tmp",
        std_process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&temporary, encoded).map_err(|error| format!("write activity cache temporary file: {error}"))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("replace activity cache: {error}"));
    }
    Ok(())
}

fn materialize(cache: &ActivityCache, now: i64) -> Vec<WorktreeActivity> {
    cache
        .worktrees
        .iter()
        .map(|cached| {
            let recent_at = cached.recent_activity_at.filter(|timestamp| in_activity_window(*timestamp, now));
            let recent_source = recent_at.and_then(|_| cached.recent_activity_source.clone());
            let mut agents = cached
                .agents
                .iter()
                .filter(|agent| {
                    agent.last_activity_at.is_some_and(|timestamp| in_activity_window(timestamp, now))
                        || (agent.evidence == "process" && agent.last_activity_at.is_none())
                })
                .cloned()
                .collect::<Vec<_>>();
            agents::sort_agents(&mut agents);
            WorktreeActivity {
                path: cached.path.clone(),
                branch: cached.branch.clone(),
                recent_activity_at: recent_at,
                recent_activity_source: recent_source,
                agents,
                detail: cached.detail.clone(),
            }
        })
        .collect()
}

fn scan(worktrees: &[Worktree], paths: &[String], now: i64, previous: Option<&ActivityCache>) -> ActivityCache {
    let previous = previous
        .filter(|cache| cache.scanned_at >= now.saturating_sub(ACTIVITY_WINDOW_SECONDS) && cache.scanned_at <= now);
    let mut agent_groups = agents::discover(worktrees, now).into_iter();
    let mut cached_worktrees = Vec::with_capacity(worktrees.len());
    for (index, worktree) in worktrees.iter().enumerate() {
        let previous_worktree = previous.and_then(|cache| cache.worktrees.get(index));
        let agents = agent_groups.next().unwrap_or_default();
        cached_worktrees.push(scan_worktree(worktree, worktrees, previous_worktree, now, agents));
    }
    ActivityCache {
        version: CACHE_VERSION,
        scanned_at: now,
        worktree_paths: paths.to_vec(),
        worktrees: cached_worktrees,
    }
}

fn scan_worktree(
    worktree: &Worktree,
    worktrees: &[Worktree],
    previous: Option<&CachedWorktree>,
    now: i64,
    agents: Vec<AgentObservation>,
) -> CachedWorktree {
    let head = head_reflog(&worktree.path);
    let top_level = top_level_mtime(&worktree.path);
    let snapshot = git_snapshot(&worktree.path);
    let snapshot_changed = previous.is_some_and(|previous| {
        snapshot.as_deref().is_some_and(|current| {
            previous.git_snapshot.as_deref().is_some_and(|previous_snapshot| previous_snapshot != current)
        })
    });

    let (recent_activity_at, recent_activity_source) =
        if let Some(timestamp) = head.filter(|timestamp| in_activity_window(*timestamp, now)) {
            (Some(timestamp), Some("head_reflog"))
        } else if let Some(timestamp) = top_level.filter(|timestamp| in_activity_window(*timestamp, now)) {
            (Some(timestamp), Some("top_level_mtime"))
        } else if snapshot_changed {
            (Some(now), Some("git_snapshot"))
        } else if let Some(timestamp) = recursive_mtime(&worktree.path, worktrees, now) {
            (Some(timestamp), Some("recursive_mtime"))
        } else {
            (None, None)
        };

    CachedWorktree {
        path: worktree.path.to_string_lossy().into_owned(),
        branch: worktree.branch.clone(),
        recent_activity_at,
        recent_activity_source: recent_activity_source.map(str::to_owned),
        agents,
        detail: None,
        git_snapshot: snapshot,
    }
}

fn head_reflog(path: &Path) -> Option<i64> {
    let output = output_in_worktree(path, ["reflog", "show", "HEAD", "--date=unix", "-n", "1", "--format=%gd"]).ok()?;
    if !output.status.success() {
        return None;
    }
    let selector = String::from_utf8_lossy(&output.stdout).lines().next()?.trim().to_owned();
    selector.rsplit_once("@{")?.1.strip_suffix('}')?.parse::<i64>().ok()
}

fn top_level_mtime(root: &Path) -> Option<i64> {
    let entries = fs::read_dir(root).ok()?;
    let mut latest: Option<i64> = None;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() == ".git" {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        let Some(timestamp) = system_time_seconds(modified) else {
            continue;
        };
        latest = Some(latest.map_or(timestamp, |current| current.max(timestamp)));
    }
    latest
}

fn git_snapshot(path: &Path) -> Option<String> {
    let output = output_in_worktree(
        path,
        ["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"],
    )
    .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(hash_snapshot(&output.stdout))
}

fn hash_snapshot(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn recursive_mtime(root: &Path, worktrees: &[Worktree], now: i64) -> Option<i64> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if directory == root && entry.file_name().to_string_lossy() == ".git" {
                continue;
            }
            let path = entry.path();
            if worktrees.iter().any(|other| other.path != root && same_path(&path, &other.path)) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            let Ok(modified) = metadata.modified() else {
                continue;
            };
            if let Some(timestamp) = system_time_seconds(modified)
                && in_activity_window(timestamp, now)
            {
                return Some(timestamp);
            }
            if file_type.is_dir() {
                pending.push(path);
            }
        }
    }
    None
}

fn system_time_seconds(time: SystemTime) -> Option<i64> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(duration.as_secs()).ok()
}
