use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    chronology::newest_first,
    git::{Repo, same_path},
    harness,
};

use super::{messages, now_seconds};

mod activity;

pub(crate) use activity::ObservedActivity;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct AgentLocation {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct AgentRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub task: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub locations: Vec<AgentLocation>,
    pub registered_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize)]
pub(crate) struct ObservedWorktree {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub detached: bool,
    pub main: bool,
    pub changed_files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_commit_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_identity: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct AgentReport {
    #[serde(flatten)]
    pub participant: AgentRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_observed_activity: Option<ObservedActivity>,
}

#[derive(Serialize)]
pub(crate) struct AgentList {
    pub participants: Vec<AgentReport>,
    pub worktrees: Vec<ObservedWorktree>,
}

#[derive(Clone, Copy)]
pub(crate) struct RegisterRequest<'a> {
    pub task: &'a str,
    pub id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub locations: &'a [String],
    pub session: Option<&'a str>,
    pub identity: Option<&'a str>,
    pub model: Option<&'a str>,
}

pub(crate) fn register(repo: &Repo, directory: &Path, request: RegisterRequest<'_>) -> Result<AgentRecord, String> {
    let task = request.task.trim();
    if task.is_empty() {
        return Err("registration task cannot be empty".to_owned());
    }

    let existing = match request.id {
        Some(id) => {
            validate_id(id)?;
            Some(load_record(repo, id)?.ok_or_else(|| format!("participant '{id}' is not registered locally"))?)
        }
        None => None,
    };
    let id = match &existing {
        Some(record) => record.id.clone(),
        None => generate_id(),
    };
    let name = match request.name {
        Some(name) => Some(validate_name(name)?),
        None => existing.as_ref().and_then(|record| record.name.clone()),
    }
    .ok_or_else(|| "agent name is required; pass --name <NAME>".to_owned())?;
    let current_branch = repo.current_branch().ok().flatten().filter(|branch| branch != "HEAD");
    let locations = if request.locations.is_empty() {
        match &existing {
            Some(record) => record.locations.clone(),
            None => vec![location_for(repo, directory, repo.work_tree(), current_branch.as_deref())?],
        }
    } else {
        let mut resolved = Vec::new();
        for location in request.locations {
            let candidate = resolve_location_path(directory, location);
            resolved.push(location_for(repo, directory, &candidate, current_branch.as_deref())?);
        }
        resolved
    };
    let session_id = request
        .session
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(session_from_environment)
        .or_else(|| existing.as_ref().and_then(|record| record.session_id.clone()));
    let identity = match request.identity {
        Some(identity) => Some(messages::validate_identity(identity)?),
        None => match &existing {
            Some(record) => record.identity.clone(),
            None => messages::configured_identity(repo)?,
        },
    };
    let model = match request.model {
        Some(model) => validate_model(model)?,
        None => existing
            .as_ref()
            .and_then(|record| record.model.clone())
            .ok_or_else(|| "agent model is required; pass --model <MODEL>".to_owned())?,
    };
    let now = now_seconds();
    let record = AgentRecord {
        id,
        name: Some(name),
        task: task.to_owned(),
        identity,
        model: Some(model),
        session_id,
        locations,
        registered_at: existing.as_ref().map_or(now, |record| record.registered_at),
        updated_at: now,
    };
    save_record(repo, &record)?;
    Ok(record)
}

pub(crate) fn list(repo: &Repo) -> Result<AgentList, String> {
    let records = load_records(repo)?;
    let message_activity = messages::latest_activity_by_identity(repo)?;
    let mut participants = records
        .into_iter()
        .map(|participant| {
            let last_observed_activity = activity::latest_activity(repo, &participant, &message_activity);
            AgentReport { participant, last_observed_activity }
        })
        .collect::<Vec<_>>();
    participants.sort_by(|left, right| {
        let left_at =
            left.last_observed_activity.as_ref().map_or(left.participant.updated_at, |activity| activity.observed_at);
        let right_at =
            right.last_observed_activity.as_ref().map_or(right.participant.updated_at, |activity| activity.observed_at);
        right_at
            .cmp(&left_at)
            .then_with(|| right.participant.updated_at.cmp(&left.participant.updated_at))
            .then_with(|| left.participant.id.cmp(&right.participant.id))
    });
    let mut worktrees = Vec::new();
    for entry in repo.list_worktrees()? {
        let changed_files = repo.worktree_change_count(&entry.path).ok();
        let last_commit = repo.worktree_last_commit(&entry.path).ok().flatten();
        let message_identity = messages::configured_identity_at(&entry.path);
        worktrees.push(ObservedWorktree {
            path: entry.path.display().to_string(),
            branch: (!entry.branch.is_empty()).then_some(entry.branch),
            detached: entry.detached,
            main: entry.main,
            changed_files,
            last_commit_at: last_commit.as_ref().map(|commit| commit.timestamp),
            last_commit: last_commit.map(|commit| commit.subject),
            message_identity,
        });
    }
    newest_first(&mut worktrees, |worktree| worktree.last_commit_at, |left, right| left.path.cmp(&right.path));
    Ok(AgentList { participants, worktrees })
}

fn session_from_environment() -> Option<String> {
    harness::session_from_environment()
}

fn resolve_location_path(directory: &Path, location: &str) -> PathBuf {
    let path = Path::new(location);
    let absolute = if path.is_absolute() { path.to_owned() } else { directory.join(path) };
    absolute.canonicalize().unwrap_or(absolute)
}

fn location_for(
    repo: &Repo,
    _directory: &Path,
    path: &Path,
    current_branch: Option<&str>,
) -> Result<AgentLocation, String> {
    let entry = repo.list_worktrees()?.into_iter().find(|entry| same_path(&entry.path, path));
    let branch = match entry {
        Some(entry) if !entry.branch.is_empty() => Some(entry.branch),
        Some(_) => None,
        None => {
            if same_path(repo.work_tree(), path) {
                current_branch.map(str::to_owned)
            } else {
                None
            }
        }
    };
    Ok(AgentLocation { path: path.canonicalize().unwrap_or_else(|_| path.to_owned()).display().to_string(), branch })
}

fn agents_dir(repo: &Repo) -> Result<PathBuf, String> {
    Ok(repo.common_git_dir()?.join("gitflow").join("agents"))
}

fn record_path(repo: &Repo, id: &str) -> Result<PathBuf, String> {
    Ok(agents_dir(repo)?.join(format!("{id}.json")))
}

fn load_record(repo: &Repo, id: &str) -> Result<Option<AgentRecord>, String> {
    let path = record_path(repo, id)?;
    match fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str(&contents)
            .map(Some)
            .map_err(|error| format!("read registration {}: {error}", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("read registration {}: {error}", path.display())),
    }
}

fn load_records(repo: &Repo) -> Result<Vec<AgentRecord>, String> {
    let directory = agents_dir(repo)?;
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("read local agent registrations: {error}")),
    };
    let mut records = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("read local agent registrations: {error}"))?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let contents =
            fs::read_to_string(&path).map_err(|error| format!("read registration {}: {error}", path.display()))?;
        let record: AgentRecord = serde_json::from_str(&contents)
            .map_err(|error| format!("parse registration {}: {error}", path.display()))?;
        records.push(record);
    }
    records.sort_by(|left, right| left.registered_at.cmp(&right.registered_at).then_with(|| left.id.cmp(&right.id)));
    Ok(records)
}

fn save_record(repo: &Repo, record: &AgentRecord) -> Result<(), String> {
    validate_id(&record.id)?;
    let directory = agents_dir(repo)?;
    fs::create_dir_all(&directory)
        .map_err(|error| format!("create local agent registration storage {}: {error}", directory.display()))?;
    let contents = serde_json::to_vec_pretty(record)
        .map_err(|error| format!("serialize registration '{}': {error}", record.id))?;
    let temporary = directory.join(format!(".{}.{}.tmp", record.id, NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    fs::write(&temporary, contents).map_err(|error| format!("write registration '{}': {error}", record.id))?;
    let target = directory.join(format!("{}.json", record.id));
    if let Err(error) = fs::rename(&temporary, &target) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("save registration '{}': {error}", record.id));
    }
    Ok(())
}

fn generate_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_nanos());
    let counter = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("agent-{nanos:x}-{:x}-{counter:x}", process::id())
}

fn validate_name(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("agent name cannot be empty".to_owned());
    }
    if trimmed.chars().any(|character| character.is_control()) {
        return Err("agent name cannot contain control characters".to_owned());
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn validate_model(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("agent model cannot be empty".to_owned());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("agent model cannot contain control characters".to_owned());
    }
    Ok(trimmed.to_owned())
}

/// Return the model reported by the most recently updated local participant
/// whose recorded session id matches the caller's session environment.
/// Worktree and identity matches alone are not enough because checkouts and
/// identities can be reused by later callers.
pub(crate) fn registered_model(repo: &Repo) -> Option<(String, Option<String>, Option<String>)> {
    let session_id = session_from_environment()?;
    registered_model_for_session(repo, &session_id)
}

/// Return the model reported by the most recently updated local participant
/// whose recorded session id exactly matches `session_id`.
pub(crate) fn registered_model_for_session(
    repo: &Repo,
    session_id: &str,
) -> Option<(String, Option<String>, Option<String>)> {
    let records = load_records(repo).ok()?;
    let selected = records
        .into_iter()
        .filter(|record| record.model.is_some() && record.session_id.as_deref() == Some(session_id))
        .max_by(|left, right| left.updated_at.cmp(&right.updated_at).then_with(|| left.id.cmp(&right.id)))?;
    Some((selected.model?, selected.name, selected.session_id))
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id == "." || id == ".." {
        return Err("participant id cannot be empty".to_owned());
    }
    if !id.chars().all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character)) {
        return Err(format!("invalid participant id '{id}'"));
    }
    Ok(())
}
