use std::{
    collections::BTreeMap,
    path::Path,
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    git::{ConfigScope, Repo, branch_name_is_valid, read_config},
    provenance::{self, ProvenanceRecord},
};

mod lifecycle;
mod store;
mod sync;

pub(crate) use lifecycle::{capture_branch, consolidate_onto, map_rebased, retarget_branch};
pub(crate) use sync::{PullOutcome, PushOutcome, fetch_external, guard_local_push, push_external};

pub(crate) const LOCAL_NOTES_REF: &str = "refs/notes/messages/local";
pub(crate) const EXTERNAL_NOTES_REF: &str = "refs/notes/messages/external";
pub(crate) const IDENTITY_KEY: &str = "gitflow.messages.identity";

pub(super) const NOTES_REFS: [&str; 2] = [LOCAL_NOTES_REF, EXTERNAL_NOTES_REF];

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "record", rename_all = "snake_case")]
pub(crate) enum MessageRecord {
    Message {
        id: String,
        branch: String,
        from: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender_branch: Option<String>,
        body: String,
        created_at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_reply_to: Option<String>,
    },
    Handled {
        id: String,
        message_id: String,
        by: String,
        action: String,
        at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_id: Option<String>,
    },
}

impl ProvenanceRecord for MessageRecord {
    fn record_key(&self) -> &str {
        match self {
            Self::Message { id, .. } | Self::Handled { id, .. } => id,
        }
    }

    fn record_time(&self) -> i64 {
        match self {
            Self::Message { created_at, .. } => *created_at,
            Self::Handled { at, .. } => *at,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Message {
    pub id: String,
    pub branch: String,
    pub from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender_branch: Option<String>,
    pub body: String,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_reply_to: Option<String>,
    pub commit: String,
    pub external: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handled: Option<Handling>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Handling {
    pub by: String,
    pub action: String,
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct MessageActivity {
    pub observed_at: i64,
    pub actor: String,
    pub action: String,
    pub branch: String,
    pub message_id: String,
}

pub(crate) struct ReplyOutcome {
    pub message: Message,
    pub in_reply_to: String,
    pub acknowledged: bool,
}

pub(crate) struct DeleteOutcome {
    pub message_id: String,
    pub branch: String,
    pub external: bool,
    pub already_handled: bool,
}

pub(crate) fn identity(repo: &Repo) -> Result<String, String> {
    configured_identity(repo)?
        .ok_or_else(|| format!("no message identity configured; set {IDENTITY_KEY} or git user.email"))
}

pub(crate) fn configured_identity(repo: &Repo) -> Result<Option<String>, String> {
    Ok(configured_identity_with_source(repo)?.map(|(identity, _)| identity))
}

/// Best-effort identity lookup for an observed worktree. Missing or unreadable
/// worktrees simply have no reported identity, like other observed worktree
/// facts.
pub(crate) fn configured_identity_at(directory: &Path) -> Option<String> {
    let repo = Repo::open(directory).ok()?;
    configured_identity(&repo).ok().flatten()
}

pub(crate) fn configured_identity_with_source(repo: &Repo) -> Result<Option<(String, &'static str)>, String> {
    for (key, source) in [(IDENTITY_KEY, IDENTITY_KEY), ("user.email", "user.email")] {
        let configured = read_config(repo.work_tree(), key, &ConfigScope::Default)
            .map_err(|error| format!("read message identity from {key}: {error}"))?;
        if let Some(value) = configured.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()) {
            return validate_identity(&value).map(|identity| Some((identity, source)));
        }
    }
    Ok(None)
}

pub(crate) fn send(repo: &Repo, branch: &str, external: bool, body: &str) -> Result<Message, String> {
    let from = identity(repo)?;
    let branch = validate_branch(repo, branch)?;
    let body = validate_body(body)?;
    let commit = store::branch_commit(repo, &branch)?;
    let sender_branch = current_branch(repo)?;
    let id = generate_id("msg");
    let created_at = super::now_seconds();
    let record = MessageRecord::Message {
        id: id.clone(),
        branch: branch.clone(),
        from: from.clone(),
        sender_branch: sender_branch.clone(),
        body: body.clone(),
        created_at,
        in_reply_to: None,
    };
    let notes_ref = if external { EXTERNAL_NOTES_REF } else { LOCAL_NOTES_REF };
    store::append_records(repo, notes_ref, &commit, &[record])?;
    Ok(Message {
        id,
        branch,
        from,
        sender_branch,
        body,
        created_at,
        in_reply_to: None,
        commit,
        external,
        handled: None,
    })
}

pub(crate) fn reply(
    repo: &Repo,
    reference: &str,
    branch_override: Option<&str>,
    body: &str,
) -> Result<ReplyOutcome, String> {
    let from = identity(repo)?;
    let current = current_branch(repo)?.ok_or_else(|| "replying requires a checked-out branch".to_owned())?;
    let target = find_message_for_branch(repo, &current, reference)?;
    let target_branch = match branch_override {
        Some(branch) => validate_branch(repo, branch)?,
        None => target.sender_branch.clone().ok_or_else(|| {
            format!(
                "message '{}' did not record a sender branch; pass '--branch <BRANCH>' to choose the reply branch",
                target.id
            )
        })?,
    };
    let body = validate_body(body)?;
    let commit = store::branch_commit(repo, &target_branch)?;
    let reply_id = generate_id("msg");
    let now = super::now_seconds();
    let reply_record = MessageRecord::Message {
        id: reply_id.clone(),
        branch: target_branch.clone(),
        from: from.clone(),
        sender_branch: Some(current.clone()),
        body: body.clone(),
        created_at: now,
        in_reply_to: Some(target.id.clone()),
    };
    let notes_ref = if target.external { EXTERNAL_NOTES_REF } else { LOCAL_NOTES_REF };
    let acknowledged = target.handled.is_none();
    store::with_lock(repo, || {
        provenance::persist_records::<MessageRecord>(repo, notes_ref, &commit, &[reply_record])?;
        if acknowledged {
            let handled = MessageRecord::Handled {
                id: generate_id("handled"),
                message_id: target.id.clone(),
                by: from.clone(),
                action: "replied".to_owned(),
                at: now,
                reply_id: Some(reply_id.clone()),
            };
            provenance::persist_records::<MessageRecord>(repo, notes_ref, &target.commit, &[handled])?;
        }
        Ok(())
    })?;
    Ok(ReplyOutcome {
        message: Message {
            id: reply_id,
            branch: target_branch,
            from,
            sender_branch: Some(current),
            body,
            created_at: now,
            in_reply_to: Some(target.id.clone()),
            commit,
            external: target.external,
            handled: None,
        },
        in_reply_to: target.id,
        acknowledged,
    })
}

pub(crate) fn delete(repo: &Repo, reference: &str) -> Result<DeleteOutcome, String> {
    let by = identity(repo)?;
    let current = current_branch(repo)?.ok_or_else(|| "deleting a message requires a checked-out branch".to_owned())?;
    let target = find_message_for_branch(repo, &current, reference)?;
    if target.handled.is_some() {
        return Ok(DeleteOutcome {
            message_id: target.id,
            branch: target.branch,
            external: target.external,
            already_handled: true,
        });
    }
    let notes_ref = if target.external { EXTERNAL_NOTES_REF } else { LOCAL_NOTES_REF };
    let record = MessageRecord::Handled {
        id: generate_id("handled"),
        message_id: target.id.clone(),
        by,
        action: "deleted".to_owned(),
        at: super::now_seconds(),
        reply_id: None,
    };
    store::with_lock(repo, || {
        provenance::persist_records::<MessageRecord>(repo, notes_ref, &target.commit, &[record])?;
        Ok(())
    })?;
    Ok(DeleteOutcome {
        message_id: target.id,
        branch: target.branch,
        external: target.external,
        already_handled: false,
    })
}

pub(crate) fn pending_for_branch(repo: &Repo, branch: &str) -> Result<Vec<Message>, String> {
    Ok(store::messages_for_branch(repo, branch)?.into_iter().filter(|message| message.handled.is_none()).collect())
}

pub(crate) fn list_for_branch(repo: &Repo, branch: &str, include_handled: bool) -> Result<Vec<Message>, String> {
    let messages = store::messages_for_branch(repo, branch)?;
    Ok(if include_handled {
        messages
    } else {
        messages.into_iter().filter(|message| message.handled.is_none()).collect()
    })
}

pub(crate) fn latest_activity_by_identity(repo: &Repo) -> Result<BTreeMap<String, MessageActivity>, String> {
    let loaded = store::load_all_notes(repo)?;
    let mut branches = BTreeMap::new();
    for note in &loaded {
        for record in &note.records {
            if let MessageRecord::Message { id, branch, .. } = record {
                branches.entry(id.clone()).or_insert_with(|| branch.clone());
            }
        }
    }
    let mut latest: BTreeMap<String, MessageActivity> = BTreeMap::new();
    for note in loaded {
        for record in note.records {
            let candidate = match record {
                MessageRecord::Message { id, branch, from, created_at, in_reply_to, .. } => Some(MessageActivity {
                    observed_at: created_at,
                    actor: from,
                    action: if in_reply_to.is_some() { "replied" } else { "sent" }.to_owned(),
                    branch,
                    message_id: id,
                }),
                MessageRecord::Handled { message_id, by, action, at, .. } if action == "deleted" => {
                    let branch = branches.get(&message_id).cloned().unwrap_or_default();
                    Some(MessageActivity {
                        observed_at: at,
                        actor: by,
                        action: "deleted".to_owned(),
                        branch,
                        message_id,
                    })
                }
                _ => None,
            };
            let Some(candidate) = candidate else {
                continue;
            };
            let replace =
                latest.get(&candidate.actor).is_none_or(|current| candidate.observed_at > current.observed_at);
            if replace {
                latest.insert(candidate.actor.clone(), candidate);
            }
        }
    }
    Ok(latest)
}

fn find_message_for_branch(repo: &Repo, branch: &str, reference: &str) -> Result<Message, String> {
    let reference = reference.trim();
    if reference.is_empty() {
        return Err("message id cannot be empty".to_owned());
    }
    let messages = store::messages_for_branch(repo, branch)?;
    let matches = messages
        .into_iter()
        .filter(|message| message.id == reference || message.id.starts_with(reference))
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [] => Err(format!("message '{reference}' not found for branch '{branch}'")),
        [message] => Ok(message.clone()),
        _ => Err(format!("message id '{reference}' is ambiguous")),
    }
}

fn validate_branch(repo: &Repo, branch: &str) -> Result<String, String> {
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        return Err("message branch cannot be empty".to_owned());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("message branch cannot contain control characters".to_owned());
    }
    if trimmed == "HEAD" {
        return Err("messages must target a named branch, not HEAD".to_owned());
    }
    if !branch_name_is_valid(repo.work_tree(), trimmed).map_err(|error| format!("validate branch name: {error}"))? {
        return Err(format!("invalid branch name '{trimmed}'"));
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn validate_identity(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("message identity cannot be empty".to_owned());
    }
    if trimmed.chars().any(|character| character.is_control()) {
        return Err("message identity cannot contain control characters".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn validate_body(body: &str) -> Result<String, String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err("message text cannot be empty".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn current_branch(repo: &Repo) -> Result<Option<String>, String> {
    Ok(repo.current_branch()?.filter(|branch| !branch.is_empty() && branch != "HEAD"))
}

fn generate_id(prefix: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_nanos());
    let counter = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{nanos:x}-{:x}-{counter:x}", process::id())
}
